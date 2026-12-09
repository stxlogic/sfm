use super::{identity, open_child, DeleteWorkspace, Identity};
use rustix::fd::OwnedFd;
use rustix::fs::{
    flock, fsync, openat2, renameat_with, unlinkat, AtFlags, FlockOperation, Mode, OFlags,
    RenameFlags, ResolveFlags, CWD,
};
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static RECOVERY_DIR: OnceLock<PathBuf> = OnceLock::new();
const MAX_RECORD_BYTES: u64 = 256 * 1024;

type IdentityKey = ((u32, u32), u64, u32, Option<(i64, u32)>);

fn key(id: Identity) -> IdentityKey {
    (id.device, id.inode, id.kind.as_raw_mode(), id.created)
}

#[derive(Deserialize, Serialize)]
struct Record {
    workspace: Vec<u8>,
    workspace_id: IdentityKey,
    workspace_parent_id: IdentityKey,
    parent: Vec<u8>,
    parent_id: IdentityKey,
    name: Vec<u8>,
    entry_id: IdentityKey,
}

pub(crate) fn configure(config: &Path) {
    let _ = RECOVERY_DIR.set(config.join("delete-recovery"));
}

pub(super) fn journal_path() -> Option<PathBuf> {
    let directory = RECOVERY_DIR.get()?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let nonce = super::NEXT_WORKSPACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Some(directory.join(format!("{}-{now}-{nonce}.json", std::process::id())))
}

fn fd_path(fd: &OwnedFd) -> io::Result<PathBuf> {
    fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd()))
}

pub(super) fn record(
    journal: &Path,
    workspace: &DeleteWorkspace<'_>,
    parent: &OwnedFd,
    name: &std::ffi::CStr,
    entry: Identity,
) -> io::Result<()> {
    let record = Record {
        workspace: fd_path(&workspace.directory)?
            .as_os_str()
            .as_bytes()
            .to_vec(),
        workspace_id: key(identity(&workspace.directory)?),
        workspace_parent_id: key(identity(workspace.parent)?),
        parent: fd_path(parent)?.as_os_str().as_bytes().to_vec(),
        parent_id: key(identity(parent)?),
        name: name.to_bytes().to_vec(),
        entry_id: key(entry),
    };
    let directory = journal.parent().unwrap();
    fs::create_dir_all(directory)?;
    let (temporary, mut file) = reserve_temporary(journal)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec(&record)?)?;
        file.sync_all()?;
        crate::common::libfs::rename_noreplace(&temporary, journal)?;
        File::open(directory)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn reserve_temporary(journal: &Path) -> io::Result<(PathBuf, File)> {
    let mut temporary = None;
    let mut file = None;
    for _ in 0..1000 {
        let nonce = super::NEXT_WORKSPACE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = journal.with_extension(format!("{}-{nonce}.tmp", std::process::id()));
        match OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&candidate)
        {
            Ok(candidate_file) => {
                temporary = Some(candidate);
                file = Some(candidate_file);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Ok((
        temporary.ok_or_else(|| io::Error::other("Could not reserve recovery journal"))?,
        file.ok_or_else(|| io::Error::other("Could not open recovery journal"))?,
    ))
}

pub(super) fn clear(journal: &Path, workspace: &OwnedFd, parent: &OwnedFd) -> io::Result<()> {
    fsync(workspace)?;
    fsync(parent)?;
    remove_record(journal)
}

fn remove_record(journal: &Path) -> io::Result<()> {
    fs::remove_file(journal)?;
    File::open(journal.parent().unwrap())?.sync_all()
}

fn open_directory(path: &Path) -> io::Result<OwnedFd> {
    Ok(openat2(
        CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?)
}

pub(crate) fn recover() -> io::Result<Vec<String>> {
    let Some(directory) = RECOVERY_DIR.get() else {
        return Ok(Vec::new());
    };
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut messages = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        match recover_record(&path) {
            Ok(Some(message)) => messages.push(message),
            Ok(None) => {}
            Err(error) => messages.push(format!(
                "Recovery needs review at {}: {error}",
                path.display()
            )),
        }
    }
    Ok(messages)
}

fn recover_record(journal: &Path) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(journal)?
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(io::Error::other("Recovery record exceeds the size limit"));
    }
    let record: Record = serde_json::from_slice(&bytes)?;
    let workspace_path = Path::new(std::ffi::OsStr::from_bytes(&record.workspace));
    let parent_path = Path::new(std::ffi::OsStr::from_bytes(&record.parent));
    let name_os = std::ffi::OsStr::from_bytes(&record.name);
    let workspace_parent = workspace_path
        .parent()
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("Invalid recovery workspace path"))?;
    if !workspace_path
        .file_name()
        .is_some_and(|name| name.as_bytes().starts_with(b".efm-delete-"))
        || !parent_path.is_absolute()
        || Path::new(name_os).file_name() != Some(name_os)
        || !parent_path.starts_with(workspace_parent)
    {
        return Err(io::Error::other("Invalid recovery record paths"));
    }
    let workspace_name = CString::new(workspace_path.file_name().unwrap().as_bytes())?;
    let name = CString::new(record.name)?;
    let base = open_directory(workspace_parent)?;
    if key(identity(&base)?) != record.workspace_parent_id {
        return Err(io::Error::other(
            "Recovery workspace parent identity changed",
        ));
    }
    let workspace = open_child(&base, &workspace_name, true)?;
    if key(identity(&workspace)?) != record.workspace_id {
        return Err(io::Error::other("Recovery workspace identity changed"));
    }
    match flock(&workspace, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let retained = workspace_path.join(std::ffi::OsStr::from_bytes(name.as_bytes()));
    let staged = match open_child(&workspace, &name, false) {
        Ok(staged) => Some(staged),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let message = if let Some(staged) = staged {
        let original = parent_path.join(std::ffi::OsStr::from_bytes(name.as_bytes()));
        let restore = (|| {
            let parent = open_directory(parent_path)?;
            if key(identity(&parent)?) != record.parent_id
                || key(identity(&staged)?) != record.entry_id
            {
                return Err(io::Error::other(
                    "Recovery entry or original folder identity changed",
                ));
            }
            renameat_with(
                &workspace,
                name.as_c_str(),
                &parent,
                name.as_c_str(),
                RenameFlags::NOREPLACE,
            )?;
            Ok::<_, io::Error>(parent)
        })();
        match restore {
            Ok(parent) => {
                clear(journal, &workspace, &parent)?;
                Some(format!(
                    "Restored {} after an interrupted Move or Delete.",
                    original.display()
                ))
            }
            Err(error) => {
                return Ok(Some(format!(
                    "Could not restore {}: {error}. Review {}.",
                    original.display(),
                    retained.display()
                )))
            }
        }
    } else {
        remove_record(journal)?;
        None
    };
    if open_child(&base, &workspace_name, false)
        .ok()
        .and_then(|entry| identity(&entry).ok())
        .is_some_and(|id| key(id) == record.workspace_id)
    {
        let _ = unlinkat(&base, workspace_name.as_c_str(), AtFlags::REMOVEDIR);
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::reserve_temporary;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn recovery_temporary_names_are_unique_after_an_interrupted_writer() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "sfm-recovery-journal-{nonce}-{}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        let journal = directory.join("recovery.json");
        let (first, first_file) = reserve_temporary(&journal).unwrap();
        drop(first_file);
        let (second, second_file) = reserve_temporary(&journal).unwrap();
        drop(second_file);

        assert_ne!(first, second);
        assert!(first.exists());
        assert!(second.exists());
        fs::remove_dir_all(directory).unwrap();
    }
}
