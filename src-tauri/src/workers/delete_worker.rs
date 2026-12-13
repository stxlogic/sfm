use super::copy_worker::{is_active_workspace, ActiveWorkspace};
use crate::delete_result::{DeleteFailure, DeleteResult};
use rustix::fd::OwnedFd;
use rustix::fs::{
    fstat, mkdirat, open, openat2, renameat_with, statx, unlinkat, AtFlags, FileType, Mode, OFlags,
    RawDir, RenameFlags, ResolveFlags, StatxFlags, CWD,
};
use std::collections::HashSet;
use std::ffi::{CString, OsString};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub(crate) mod recovery;

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 128;
static NEXT_WORKSPACE: AtomicU64 = AtomicU64::new(0);

struct DeleteWorkspace<'a> {
    parent: &'a OwnedFd,
    name: CString,
    directory: OwnedFd,
    journal: Option<PathBuf>,
    _active: ActiveWorkspace,
}

#[cfg(target_os = "linux")]
fn mounted_provider(path: &Path) -> bool {
    let path_text = path.to_string_lossy();
    if path_text.contains("/gvfs/")
        || path_text.contains("/.gvfs/")
        || path_text.contains("/.cache/gvfs/")
        || path_text.starts_with("smb://")
        || path_text.starts_with("sftp://")
        || path_text.starts_with("dav://")
        || path_text.starts_with("davs://")
        || path_text.starts_with("ftp://")
    {
        return true;
    }

    crate::common::devices::filesystem_type(path)
        .as_deref()
        .is_some_and(crate::common::devices::network_filesystem)
}

#[cfg(not(target_os = "linux"))]
fn mounted_provider(_path: &Path) -> bool {
    false
}

impl<'a> DeleteWorkspace<'a> {
    fn create(parent: &'a OwnedFd, parent_path: &Path) -> io::Result<Self> {
        let parent_stat = fstat(parent)?;
        let provider_managed = mounted_provider(parent_path);
        for _ in 0..1000 {
            let nonce = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
            let name = format!(".efm-delete-{}-{nonce}", std::process::id());
            let active = ActiveWorkspace::register(
                parent_stat.st_dev,
                parent_stat.st_ino,
                OsString::from(&name),
            );
            let name = CString::new(name).unwrap();
            match mkdirat(parent, name.as_c_str(), Mode::RWXU) {
                Ok(()) => {
                    let directory = open_child(parent, &name, true)?;
                    let stat = fstat(&directory)?;
                    if !provider_managed
                        && (stat.st_uid != unsafe { libc::geteuid() } || stat.st_mode & 0o077 != 0)
                    {
                        return Err(io::Error::other("Delete workspace is not private"));
                    }
                    if !provider_managed {
                        rustix::fs::flock(&directory, rustix::fs::FlockOperation::LockExclusive)?;
                    }
                    return Ok(Self {
                        parent,
                        name,
                        directory,
                        journal: recovery::journal_path(),
                        _active: active,
                    });
                }
                Err(rustix::io::Errno::EXIST) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(io::Error::other("Could not reserve a delete workspace"))
    }

    fn fd_path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.directory.as_raw_fd()))
    }
}

impl Drop for DeleteWorkspace<'_> {
    fn drop(&mut self) {
        if let Ok(current) = open_child(self.parent, &self.name, false) {
            if identity(&current)
                .ok()
                .is_some_and(|id| identity(&self.directory).ok() == Some(id))
            {
                // A workspace containing retained data must survive failure or cancellation.
                let _ = unlinkat(self.parent, self.name.as_c_str(), AtFlags::REMOVEDIR);
            }
        }
    }
}

/**
 * Represents the identity of a filesystem entry.
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    device: (u32, u32),
    inode: u64,
    kind: FileType,
    created: Option<(i64, u32)>,
}

/**
 * Represents a planned filesystem entry for deletion.
 */
#[derive(Debug)]
struct PlannedEntry {
    name: CString,
    identity: Identity,
    children: Vec<PlannedEntry>,
}

/**
 * Represents the plan for deleting a set of filesystem entries.
 */
pub struct DeletePlan {
    parent: OwnedFd,
    parent_path: PathBuf,
    parent_identity: Identity,
    entries: Vec<PlannedEntry>,
    total: usize,
}

/**
 * Checks if delete operations are supported on the current platform.
 *
 * # Returns
 * * `true` if delete is supported, `false` otherwise.
 */
pub fn supported() -> bool {
    openat2(
        CWD,
        ".",
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )
    .is_ok()
}

/**
 * Checks if the delete operation has been cancelled.
 *
 * # Arguments
 * * `flag` - The atomic flag indicating cancellation.
 *
 * # Returns
 * * `Ok(())` if the operation has not been cancelled.
 * * `Err` with an `Interrupted` error if the operation has been cancelled.
 */
fn cancelled(flag: &AtomicBool) -> io::Result<()> {
    if flag.load(Ordering::Acquire) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Delete cancelled",
        ))
    } else {
        Ok(())
    }
}

/**
 * Retrieves the identity of a filesystem entry.
 *
 * # Arguments
 * * `fd` - The file descriptor of the entry.
 *
 * # Returns
 * * `Ok(Identity)` with the entry's identity.
 * * `Err` if the identity could not be determined.
 */
fn identity(fd: &OwnedFd) -> io::Result<Identity> {
    let stat = statx(
        fd,
        "",
        AtFlags::EMPTY_PATH,
        StatxFlags::TYPE | StatxFlags::INO | StatxFlags::BTIME,
    )?;
    let available = StatxFlags::from_bits_retain(stat.stx_mask);
    if !available.contains(StatxFlags::TYPE | StatxFlags::INO) {
        return Err(io::Error::other(
            "The filesystem did not provide an entry identity",
        ));
    }
    Ok(Identity {
        device: (stat.stx_dev_major, stat.stx_dev_minor),
        inode: stat.stx_ino,
        kind: FileType::from_raw_mode(u32::from(stat.stx_mode)),
        created: available
            .contains(StatxFlags::BTIME)
            .then_some((stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec)),
    })
}

/**
 * Opens a child entry relative to a parent directory.
 *
 * # Arguments
 * * `parent` - The file descriptor of the parent directory.
 * * `name` - The name of the child entry.
 * * `directory` - Flag indicating if the child is a directory.
 *
 * # Returns
 * * `Ok(OwnedFd)` with the file descriptor of the child entry.
 * * `Err` if the entry could not be opened.
 */
fn open_child(parent: &OwnedFd, name: &CString, directory: bool) -> io::Result<OwnedFd> {
    let flags = if directory {
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
    } else {
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC
    };
    openat2(
        parent,
        name.as_c_str(),
        flags,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )
    .map_err(Into::into)
}

/**
 * Scans a filesystem entry and plans its deletion.
 *
 * # Arguments
 * * `parent` - The file descriptor of the parent directory.
 * * `name` - The name of the entry to scan.
 * * `depth` - The current depth of the scan.
 * * `count` - The current count of scanned entries.
 * * `flag` - The atomic flag indicating cancellation.
 * * `progress` - The callback to report progress.
 *
 * # Returns
 * * `Ok(PlannedEntry)` with the planned deletion entry.
 * * `Err` if the scan could not be completed.
 */
fn scan_entry(
    parent: &OwnedFd,
    name: CString,
    depth: usize,
    count: &mut usize,
    flag: &AtomicBool,
    progress: &mut impl FnMut(usize),
) -> io::Result<PlannedEntry> {
    cancelled(flag)?;
    if depth > MAX_DEPTH || *count >= MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Delete scan limit exceeded",
        ));
    }
    let entry = open_child(parent, &name, false)?;
    let entry_identity = identity(&entry)?;
    *count += 1;
    progress(*count);
    cancelled(flag)?;

    let mut children = Vec::new();
    if entry_identity.kind == FileType::Directory {
        let directory = open_child(parent, &name, true)?;
        if identity(&directory)? != entry_identity {
            return Err(io::Error::other("Directory changed during delete scan"));
        }
        let mut buffer = [MaybeUninit::uninit(); 8192];
        let mut iterator = RawDir::new(&directory, &mut buffer);
        while let Some(result) = iterator.next() {
            cancelled(flag)?;
            let entry = result?;
            let child_name = entry.file_name();
            if child_name.to_bytes() == b"." || child_name.to_bytes() == b".." {
                continue;
            }
            children.push(scan_entry(
                &directory,
                child_name.to_owned(),
                depth + 1,
                count,
                flag,
                progress,
            )?);
        }
    }
    Ok(PlannedEntry {
        name,
        identity: entry_identity,
        children,
    })
}

/**
 * Scans a list of filesystem entries and plans their deletion.
 *
 * # Arguments
 * * `parent` - The path of the parent directory.
 * * `names` - The list of entry names to scan.
 * * `flag` - The atomic flag indicating cancellation.
 * * `progress` - The callback to report progress.
 *
 * # Returns
 * * `Ok(DeletePlan)` with the planned deletion for the entries.
 * * `Err` if the scan could not be completed.
 */
pub fn scan(
    parent: &Path,
    names: &[String],
    flag: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> io::Result<DeletePlan> {
    cancelled(flag)?;
    if super::copy_worker::is_mtp_path(parent)
        && !parent.parent().is_some_and(super::copy_worker::is_mtp_path)
    {
        return Err(io::Error::other(
            "Open the phone storage before deleting files",
        ));
    }
    if !parent.is_absolute() || names.is_empty() || names.len() > MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid delete selection",
        ));
    }
    let directory = open(
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let mut unique = HashSet::new();
    let mut entries = Vec::new();
    let mut total = 0;
    for name in names {
        let mut components = Path::new(name).components();
        if !matches!(components.next(), Some(Component::Normal(value)) if value == std::ffi::OsStr::new(name))
            || components.next().is_some()
            || !unique.insert(name)
            || is_active_workspace(&parent.join(name))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid delete entry name",
            ));
        }
        let name = CString::new(name.as_bytes()).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "Invalid delete entry name")
        })?;
        entries.push(scan_entry(
            &directory,
            name,
            0,
            &mut total,
            flag,
            &mut progress,
        )?);
    }
    Ok(DeletePlan {
        parent_identity: identity(&directory)?,
        parent_path: parent.to_owned(),
        parent: directory,
        entries,
        total,
    })
}

/**
 * Verifies that a planned entry has not changed since the scan.
 *
 * # Arguments
 * * `parent` - The file descriptor of the parent directory.
 * * `entry` - The planned entry to verify.
 *
 * # Returns
 * * `Ok(())` if the entry has not changed.
 * * `Err` if the entry has changed since the scan.
 */
fn verify_entry(parent: &OwnedFd, entry: &PlannedEntry) -> io::Result<OwnedFd> {
    let current = open_child(parent, &entry.name, false)?;
    if identity(&current)? != entry.identity {
        return Err(io::Error::other("Entry changed since delete scan"));
    }
    Ok(current)
}

/**
 * Removes a planned filesystem entry.
 *
 * # Arguments
 * * `parent` - The file descriptor of the parent directory.
 * * `entry` - The planned entry to remove.
 * * `verify_ancestors` - Callback to verify ancestor directories.
 * * `path` - The path of the entry to remove.
 * * `check` - Callback to perform additional checks on the path.
 * * `flag` - The atomic flag indicating cancellation.
 * * `removed` - The count of removed entries.
 * * `total` - The total number of entries to remove.
 * * `progress` - The callback to report progress.
 *
 * # Returns
 * * `Ok(())` if the entry was successfully removed.
 * * `Err` if the removal failed.
 */
fn remove_entry(
    parent: &OwnedFd,
    entry: &PlannedEntry,
    workspace: Option<&DeleteWorkspace<'_>>,
    verify_ancestors: &dyn Fn() -> io::Result<()>,
    path: &Path,
    check: &dyn Fn(&Path, &Path, FileType) -> io::Result<()>,
    flag: &AtomicBool,
    removed: &mut usize,
    total: usize,
    progress: &mut impl FnMut(usize, usize),
) -> io::Result<()> {
    cancelled(flag)?;
    verify_ancestors()?;
    verify_entry(parent, entry)?;
    if entry.identity.kind == FileType::Directory {
        let directory = open_child(parent, &entry.name, true)?;
        if identity(&directory)? != entry.identity {
            return Err(io::Error::other("Directory changed since delete scan"));
        }
        let verify_current = || {
            verify_ancestors()?;
            verify_entry(parent, entry).map(drop)
        };
        for child in &entry.children {
            cancelled(flag)?;
            verify_current()?;
            remove_entry(
                &directory,
                child,
                workspace,
                &verify_current,
                &path.join(std::ffi::OsStr::from_bytes(child.name.as_bytes())),
                check,
                flag,
                removed,
                total,
                progress,
            )?;
        }
    }
    cancelled(flag)?;
    verify_ancestors()?;
    // Pin the verified inode across the rename. A concurrent replacement may
    // be renamed into the workspace, but it must never be unlinked.
    let original = verify_entry(parent, entry)?;
    check(path, path, entry.identity.kind)?;
    cancelled(flag)?;
    verify_ancestors()?;
    let name = entry.name.as_c_str();
    let flags = if entry.identity.kind == FileType::Directory {
        AtFlags::REMOVEDIR
    } else {
        AtFlags::empty()
    };
    let Some(workspace) = workspace else {
        // Linux has no conditional unlink by inode. Minimize the residual
        // name-swap window by checking on the pinned parent immediately before unlink.
        verify_entry(parent, entry)?;
        unlinkat(parent, name, flags)?;
        *removed += 1;
        progress(*removed, total);
        return Ok(());
    };
    if let Some(journal) = &workspace.journal {
        recovery::record(journal, workspace, parent, name, entry.identity)?;
    }
    if let Err(error) = renameat_with(
        parent,
        name,
        &workspace.directory,
        name,
        RenameFlags::NOREPLACE,
    ) {
        if let Some(journal) = &workspace.journal {
            recovery::clear(journal, &workspace.directory, parent)?;
        }
        return Err(error.into());
    }
    #[cfg(test)]
    super::copy_worker::crash_checkpoint("delete_isolated");
    let outcome = (|| {
        let staged = verify_entry(&workspace.directory, entry)?;
        if identity(&original)? != identity(&staged)? {
            return Err(io::Error::other(
                "Entry changed while being isolated for deletion",
            ));
        }
        verify_ancestors()?;
        let staged_path = workspace
            .fd_path()
            .join(std::ffi::OsStr::from_bytes(name.to_bytes()));
        check(path, &staged_path, entry.identity.kind)?;
        cancelled(flag)?;
        verify_ancestors()?;
        unlinkat(&workspace.directory, name, flags)?;
        Ok::<(), io::Error>(())
    })();
    if let Err(error) = outcome {
        if let Err(restore) = renameat_with(
            &workspace.directory,
            name,
            parent,
            name,
            RenameFlags::NOREPLACE,
        ) {
            let workspace_path = std::fs::read_link(workspace.fd_path()).unwrap_or_else(|_| {
                PathBuf::from(std::ffi::OsStr::from_bytes(workspace.name.as_bytes()))
            });
            let retained = workspace_path.join(std::ffi::OsStr::from_bytes(name.to_bytes()));
            return Err(io::Error::other(format!(
                "{error}. Could not restore {} ({restore}). Entry retained at {}",
                path.display(),
                retained.display()
            )));
        }
        if let Some(journal) = &workspace.journal {
            recovery::clear(journal, &workspace.directory, parent)?;
        }
        return Err(error);
    }
    *removed += 1;
    progress(*removed, total);
    if let Some(journal) = &workspace.journal {
        recovery::clear(journal, &workspace.directory, parent)?;
    }
    Ok(())
}

/**
 * Methods for managing a delete plan.
 */
impl DeletePlan {
    fn verify_parent(&self) -> io::Result<()> {
        let current = open(
            &self.parent_path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        if identity(&current)? != self.parent_identity {
            return Err(io::Error::other(
                "Parent directory changed since delete scan",
            ));
        }
        Ok(())
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn execute(self, flag: &AtomicBool, progress: impl FnMut(usize, usize)) -> DeleteResult {
        // Explicit permanent deletion must work without allocating workspace
        // blocks or a recovery journal. Move cleanup still uses execute_checked.
        self.execute_plan(flag, progress, &|_, _, _| Ok(()), false)
    }

    pub fn execute_checked(
        self,
        flag: &AtomicBool,
        progress: impl FnMut(usize, usize),
        check: &dyn Fn(&Path, &Path, FileType) -> io::Result<()>,
    ) -> DeleteResult {
        // MTP can delete objects without the cross-directory move needed for isolation.
        let isolate = !super::copy_worker::is_mtp_path(&self.parent_path);
        self.execute_plan(flag, progress, check, isolate)
    }

    fn execute_plan(
        self,
        flag: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
        check: &dyn Fn(&Path, &Path, FileType) -> io::Result<()>,
        isolate: bool,
    ) -> DeleteResult {
        let mut result = DeleteResult {
            completed: Vec::new(),
            failures: Vec::new(),
            cancelled: false,
            removed: 0,
            total: self.total,
        };
        let workspace = if flag.load(Ordering::Acquire) {
            result.cancelled = true;
            return result;
        } else {
            self.verify_parent().and_then(|()| {
                isolate
                    .then(|| DeleteWorkspace::create(&self.parent, &self.parent_path))
                    .transpose()
            })
        };
        for entry in &self.entries {
            if flag.load(Ordering::Acquire) {
                result.cancelled = true;
                break;
            }
            let name = entry.name.to_string_lossy().into_owned();
            let outcome = workspace
                .as_ref()
                .map_err(|error| io::Error::other(error.to_string()))
                .and_then(|workspace| {
                    remove_entry(
                        &self.parent,
                        entry,
                        workspace.as_ref(),
                        &|| self.verify_parent(),
                        &self
                            .parent_path
                            .join(std::ffi::OsStr::from_bytes(entry.name.as_bytes())),
                        check,
                        flag,
                        &mut result.removed,
                        self.total,
                        &mut progress,
                    )
                });
            match outcome {
                Ok(()) => result.completed.push(name),
                Err(error)
                    if error.kind() == io::ErrorKind::Interrupted
                        && flag.load(Ordering::Acquire) =>
                {
                    result.cancelled = true;
                    break;
                }
                Err(error) => result.failures.push(DeleteFailure {
                    name,
                    message: error.to_string(),
                }),
            }
        }
        result
    }
}

/**
 * Unit tests for the delete worker.
 */
#[cfg(test)]
mod tests {
    use super::{scan, FileType};
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn delete_rejects_the_phone_root_before_scanning_storage() {
        let root = gio::glib::user_runtime_dir().join("gvfs/mtp:host=fixture");
        let result = scan(
            &root,
            &["Internal storage".into()],
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(
            result.err().unwrap().to_string(),
            "Open the phone storage before deleting files"
        );
    }

    #[test]
    fn delete_refuses_to_open_a_child_mount() {
        // Probe the same openat2 boundary as the scanner, without running a deletion.
        let root = fs::File::open("/").unwrap().into();
        let child = std::ffi::CString::new("proc").unwrap();
        let error = super::open_child(&root, &child, true).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EXDEV));
    }

    #[test]
    #[ignore = "requires a disposable tmpfs capped at 128 KiB and 32 inodes"]
    fn permanent_delete_on_exhausted_tmpfs() {
        let mount = std::path::PathBuf::from(std::env::var_os("SFM_TEST_TMPFS").unwrap());
        assert_eq!(
            crate::common::devices::filesystem_type(&mount).as_deref(),
            Some("tmpfs")
        );
        let directory = fs::File::open(&mount).unwrap();
        let stats = || rustix::fs::fstatvfs(&directory).unwrap();
        assert_eq!(stats().f_blocks * stats().f_frsize, 128 * 1024);
        assert_eq!(stats().f_files, 32);
        super::recovery::configure(&mount);
        for inodes in [false, true] {
            let root = tempfile::tempdir_in(&mount).unwrap();
            let selected = root.path().join("selected");
            fs::write(&selected, "release").unwrap();
            fs::write(root.path().join("keep"), "safe").unwrap();
            for index in 0..33 {
                let filler = root.path().join(index.to_string());
                let write = if inodes {
                    fs::write(filler, [])
                } else {
                    fs::write(filler, vec![0u8; 131072])
                };
                if let Err(error) = write {
                    assert_eq!(error.raw_os_error(), Some(libc::ENOSPC));
                    break;
                }
            }
            if inodes {
                assert_eq!(stats().f_favail, 0);
            } else {
                assert_eq!(stats().f_bavail, 0);
            }
            let flag = AtomicBool::new(false);
            let plan = scan(root.path(), &["selected".into()], &flag, |_| {}).unwrap();
            let result = plan.execute(&flag, |_, _| {});
            assert_eq!(result.completed, ["selected"]);
            assert!(stats().f_favail > 0 && stats().f_bavail > 0);
            assert_eq!(fs::read(root.path().join("keep")).unwrap(), b"safe");
            assert!(!mount.join("delete-recovery").exists());
        }
    }

    #[test]
    fn permanent_delete_uses_no_workspace_and_preserves_new_children() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfm-mtp-delete-{nonce}"));
        fs::create_dir_all(root.join("selected")).unwrap();
        fs::write(root.join("selected/original"), "remove").unwrap();
        fs::write(root.join("other"), "remove").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".into(), "other".into()], &flag, |_| {}).unwrap();
        fs::write(root.join("selected/new"), "keep").unwrap();
        let result = plan.execute(&flag, |_, _| {
            assert!(fs::read_dir(&root).unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".efm-delete-")
            }));
        });
        assert_eq!(result.completed, ["other"]);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.removed, 2);
        assert_eq!(fs::read(root.join("selected/new")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replacement_during_isolation_is_restored_or_retained_without_clobbering() {
        let root =
            std::env::temp_dir().join(format!("efm-tauri-delete-isolation-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let selected = root.join("selected");
        let original = root.join("original");
        fs::write(&selected, "original").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".into()], &flag, |_| {}).unwrap();
        let result = plan.execute_checked(&flag, |_, _| {}, &|path, isolated, _| {
            assert_eq!(path, isolated);
            fs::rename(path, &original)?;
            fs::write(path, "replacement")
        });
        assert_eq!(result.removed, 0);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(fs::read(&original).unwrap(), b"original");
        assert_eq!(fs::read(&selected).unwrap(), b"replacement");

        let plan = scan(&root, &["selected".into()], &flag, |_| {}).unwrap();
        let retained = std::cell::RefCell::new(None);
        let result = plan.execute_checked(&flag, |_, _| {}, &|path, isolated, _| {
            if path == isolated {
                return Ok(());
            }
            let visible =
                fs::read_link(isolated.parent().unwrap())?.join(isolated.file_name().unwrap());
            retained.replace(Some(visible));
            fs::write(path, "new occupant")?;
            Err(std::io::Error::other("Stop after isolation"))
        });
        assert_eq!(result.removed, 0);
        let retained = retained.into_inner().unwrap();
        assert!(result.failures[0]
            .message
            .contains(retained.to_str().unwrap()));
        assert_eq!(fs::read(retained).unwrap(), b"replacement");
        assert_eq!(fs::read(&selected).unwrap(), b"new occupant");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn depth_and_entry_limits_fail_without_removing_files() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-limits-{nonce}"));
        let mut deepest = root.join("selected");
        for _ in 0..=super::MAX_DEPTH {
            deepest.push("d");
        }
        fs::create_dir_all(&deepest).unwrap();
        fs::write(deepest.join("keep"), "keep").unwrap();
        let flag = AtomicBool::new(false);
        let error = scan(&root, &["selected".to_owned()], &flag, |_| {})
            .err()
            .unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(fs::read(deepest.join("keep")).unwrap(), b"keep");

        // Exercise the exact entry-budget boundary without creating 100,000 files.
        let parent = super::open(
            &root,
            super::OFlags::RDONLY | super::OFlags::DIRECTORY,
            super::Mode::empty(),
        )
        .unwrap();
        let mut count = super::MAX_ENTRIES;
        let error = super::scan_entry(
            &parent,
            std::ffi::CString::new("selected").unwrap(),
            0,
            &mut count,
            &flag,
            &mut |_| {},
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(count, super::MAX_ENTRIES);
        assert_eq!(fs::read(deepest.join("keep")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn new_children_are_retained_and_other_selections_still_complete() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-added-{nonce}"));
        fs::create_dir_all(root.join("selected")).unwrap();
        fs::write(root.join("selected/original"), "original").unwrap();
        fs::write(root.join("other"), "other").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(
            &root,
            &["selected".to_owned(), "other".to_owned()],
            &flag,
            |_| {},
        )
        .unwrap();
        fs::write(root.join("selected/new"), "keep").unwrap();
        let result = plan.execute(&flag, |_, _| {});
        assert_eq!(result.completed, vec!["other"]);
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.failures[0].name, "selected");
        assert_eq!(result.removed, 2);
        assert!(!result.cancelled);
        assert_eq!(fs::read(root.join("selected/new")).unwrap(), b"keep");
        assert!(!root.join("selected/original").exists());
        assert!(!root.join("other").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replaced_containing_folder_stops_delete() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-parent-{nonce}"));
        fs::create_dir_all(root.join("parent")).unwrap();
        fs::write(root.join("parent/selected"), "original").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(
            &root.join("parent"),
            &["selected".to_owned()],
            &flag,
            |_| {},
        )
        .unwrap();
        fs::rename(root.join("parent"), root.join("moved")).unwrap();
        fs::create_dir(root.join("parent")).unwrap();
        fs::write(root.join("parent/selected"), "replacement").unwrap();

        let result = plan.execute(&flag, |_, _| {});
        assert_eq!(result.removed, 0);
        assert!(result.completed.is_empty());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(fs::read(root.join("moved/selected")).unwrap(), b"original");
        assert_eq!(
            fs::read(root.join("parent/selected")).unwrap(),
            b"replacement"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_records_links_without_following_them() {
        assert!(super::supported());
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-scan-{nonce}"));
        fs::create_dir_all(root.join("selected/nested")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("selected/nested/file"), "file").unwrap();
        fs::write(root.join("outside/keep"), "keep").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("selected/link")).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), root.join("selected/broken")).unwrap();
        let plan = scan(
            &root,
            &["selected".to_owned()],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(plan.total, 5);
        assert_eq!(
            plan.entries[0]
                .children
                .iter()
                .filter(|entry| entry.identity.kind == FileType::Symlink)
                .count(),
            2
        );
        assert_eq!(fs::read(root.join("outside/keep")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelled_scan_and_invalid_selection_do_not_remove_entries() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-cancel-{nonce}"));
        fs::create_dir_all(root.join("selected")).unwrap();
        fs::write(root.join("selected/file"), "keep").unwrap();
        let flag = AtomicBool::new(false);
        let error = scan(&root, &["selected".to_owned()], &flag, |_| {
            flag.store(true, Ordering::Release)
        })
        .err()
        .unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        assert!(scan(
            &root,
            &["../outside".to_owned()],
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());
        assert!(scan(
            &root,
            &["selected".to_owned(), "selected".to_owned()],
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err());
        assert_eq!(fs::read(root.join("selected/file")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delete_preserves_symlink_targets_and_unselected_entries() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-links-{nonce}"));
        fs::create_dir_all(root.join("selected/nested")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("selected/nested/file"), "file").unwrap();
        fs::write(root.join("outside/keep"), "keep").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("selected/link")).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), root.join("selected/broken")).unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".to_owned()], &flag, |_| {}).unwrap();
        let result = plan.execute(&flag, |_, _| {});
        assert_eq!(result.completed, vec!["selected"]);
        assert!(result.failures.is_empty());
        assert!(!result.cancelled);
        assert_eq!(result.removed, 5);
        assert!(!root.join("selected").exists());
        assert_eq!(fs::read(root.join("outside/keep")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_stops_between_entries() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-stop-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("first"), "one").unwrap();
        fs::write(root.join("second"), "two").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(
            &root,
            &["first".to_owned(), "second".to_owned()],
            &flag,
            |_| {},
        )
        .unwrap();
        let result = plan.execute(&flag, |removed, _| {
            if removed == 1 {
                flag.store(true, Ordering::Release);
            }
        });
        assert!(result.cancelled);
        assert_eq!(result.completed, vec!["first"]);
        assert_eq!(result.removed, 1);
        assert_eq!(fs::read(root.join("second")).unwrap(), b"two");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancellation_mid_tree_preserves_remaining_entries() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-partial-{nonce}"));
        fs::create_dir_all(root.join("selected")).unwrap();
        fs::write(root.join("selected/first"), "first").unwrap();
        fs::write(root.join("selected/second"), "second").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".to_owned()], &flag, |_| {}).unwrap();
        let result = plan.execute(&flag, |removed, _| {
            if removed == 1 {
                flag.store(true, Ordering::Release);
            }
        });
        assert!(result.cancelled);
        assert!(result.completed.is_empty());
        assert_eq!(result.removed, 1);
        assert_eq!(fs::read_dir(root.join("selected")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replaced_file_is_retained_and_reported() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-file-replace-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("selected"), "original").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".to_owned()], &flag, |_| {}).unwrap();
        fs::rename(root.join("selected"), root.join("moved")).unwrap();
        fs::write(root.join("selected"), "replacement").unwrap();
        let result = plan.execute(&flag, |_, _| {});
        assert!(result.completed.is_empty());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(fs::read(root.join("moved")).unwrap(), b"original");
        assert_eq!(fs::read(root.join("selected")).unwrap(), b"replacement");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replaced_entry_and_replaced_parent_are_not_followed() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-replace-{nonce}"));
        fs::create_dir_all(root.join("selected")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("selected/file"), "original").unwrap();
        fs::write(root.join("outside/keep"), "keep").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".to_owned()], &flag, |_| {}).unwrap();
        fs::rename(root.join("selected"), root.join("moved")).unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("selected")).unwrap();
        let result = plan.execute(&flag, |_, _| {});
        assert!(result.completed.is_empty());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(fs::read(root.join("moved/file")).unwrap(), b"original");
        assert_eq!(fs::read(root.join("outside/keep")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replacing_deep_ancestor_stops_remaining_deletions() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-delete-ancestor-{nonce}"));
        fs::create_dir_all(root.join("selected/child/nested")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("selected/child/nested/first"), "first").unwrap();
        fs::write(root.join("selected/child/nested/second"), "second").unwrap();
        fs::write(root.join("outside/keep"), "keep").unwrap();
        let flag = AtomicBool::new(false);
        let plan = scan(&root, &["selected".to_owned()], &flag, |_| {}).unwrap();
        let result = plan.execute(&flag, |removed, _| {
            if removed == 1 {
                fs::rename(root.join("selected/child"), root.join("moved")).unwrap();
                std::os::unix::fs::symlink(root.join("outside"), root.join("selected/child"))
                    .unwrap();
            }
        });
        assert!(result.completed.is_empty());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.removed, 1);
        assert_eq!(fs::read(root.join("outside/keep")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(root.join("moved/nested")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
