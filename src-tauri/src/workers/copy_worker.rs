use crate::copy_result::CopyFailure;
pub use crate::copy_result::{CopyConflict, CopyResult};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 128;
static NEXT_WORKSPACE: AtomicU64 = AtomicU64::new(0);

type WorkspaceIdentity = (u64, u64, OsString);
static ACTIVE_WORKSPACES: Mutex<Vec<WorkspaceIdentity>> = Mutex::new(Vec::new());

pub(super) struct ActiveWorkspace(WorkspaceIdentity);

impl ActiveWorkspace {
    pub(super) fn register(device: u64, inode: u64, name: OsString) -> Self {
        let active = Self((device, inode, name));
        ACTIVE_WORKSPACES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(active.0.clone());
        active
    }
}

impl Drop for ActiveWorkspace {
    fn drop(&mut self) {
        ACTIVE_WORKSPACES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .retain(|workspace| workspace != &self.0);
    }
}

pub(crate) fn is_active_workspace(path: &Path) -> bool {
    let Some(name) = path.file_name().filter(|name| {
        let bytes = name.as_encoded_bytes();
        bytes.starts_with(b".efm-copy-") || bytes.starts_with(b".efm-delete-")
    }) else {
        return false;
    };
    let Some(parent) = path.parent().and_then(|parent| fs::metadata(parent).ok()) else {
        return false;
    };
    ACTIVE_WORKSPACES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .any(|(device, inode, active_name)| {
            *device == parent.dev() && *inode == parent.ino() && active_name == name
        })
}

/**
 * Represents a recovery record for the copy operation.
 */
#[derive(Deserialize, Serialize)]
struct RecoveryRecord {
    name: String,
    parent: String,
    #[serde(default)]
    workspace: Option<String>,
    original: String,
    replacement: String,
    committed: bool,
}

/**
 * Returns a unique identity string for the given path based on its metadata.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 *
 * # Returns
 * * `Ok(String)` containing the identity if successful.
 * * `Err` if the metadata could not be retrieved.
 */
fn identity(path: &Path) -> io::Result<String> {
    let stat = fs::symlink_metadata(path)?;
    Ok(format!(
        "{}:{}:{}",
        stat.dev(),
        stat.ino(),
        stat.mode() & libc::S_IFMT
    ))
}

/**
 * Returns a version string for the given path based on its metadata.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 *
 * # Returns
 * * `Ok(String)` containing the version if successful.
 * * `Err` if the metadata could not be retrieved.
 */
fn version(path: &Path) -> io::Result<String> {
    version_with_policy(path, false)
}

fn version_with_policy(path: &Path, ignore_timestamps: bool) -> io::Result<String> {
    let stat = fs::symlink_metadata(path)?;
    let identity = format!(
        "{}:{}:{}:{}",
        stat.dev(),
        stat.ino(),
        stat.mode() & libc::S_IFMT,
        if ignore_timestamps && stat.is_dir() {
            0
        } else {
            stat.len()
        }
    );
    if ignore_timestamps {
        Ok(identity)
    } else {
        Ok(format!(
            "{}:{}:{}:{}:{}",
            identity,
            stat.mtime(),
            stat.mtime_nsec(),
            stat.ctime(),
            stat.ctime_nsec()
        ))
    }
}

/**
 * Checks if the given path exists.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 *
 * # Returns
 * * `Ok(true)` if the path exists.
 * * `Ok(false)` if the path does not exist.
 * * `Err` if there was an error retrieving the metadata.
 */
fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

// Fault injection belongs only to the test executable, never the application.
#[cfg(test)]
pub(super) fn crash_checkpoint(stage: &str) {
    if std::env::var("EFM_CRASH_STAGE").as_deref() == Ok(stage) {
        let root = std::env::var_os("EFM_CRASH_ROOT").expect("crash fixture root");
        fs::write(Path::new(&root).join("checkpoint"), stage).unwrap();
        unsafe {
            libc::raise(libc::SIGSTOP);
        }
        panic!("fault child resumed instead of being killed");
    }
}

/**
 * Writes a recovery record to the workspace.
 *
 * # Arguments
 * * `workspace` - The path to the workspace directory.
 * * `record` - The recovery record to write.
 *
 * # Returns
 * * `Ok(())` if the record was successfully written.
 * * `Err` if there was an error during the write operation.
 */
fn write_record(workspace: &Path, record: &RecoveryRecord) -> io::Result<()> {
    // A killed writer can leave its temporary journal behind. Reserve a fresh
    // name so later recovery can still atomically update the durable journal.
    let (temporary, mut file) = (0..1000)
        .find_map(|_| {
            let nonce = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
            let path = workspace.join(format!("journal-{}-{nonce}.tmp", std::process::id()));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Ok(file) => Some(Ok((path, file))),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        })
        .unwrap_or_else(|| Err(io::Error::other("Could not reserve recovery journal")))?;
    serde_json::to_writer(&mut file, record)?;
    file.sync_all()?;
    #[cfg(test)]
    crash_checkpoint(if record.committed {
        "committed_journal_temporary"
    } else {
        "prepared_journal_temporary"
    });
    fs::rename(&temporary, workspace.join("journal.json"))?;
    File::open(workspace)?.sync_all()
}

/**
 * Recovers the workspace from a recovery record.
 *
 * # Arguments
 * * `parent` - The path to the parent directory of the workspace.
 * * `workspace` - The path to the workspace directory.
 *
 * # Returns
 * * `Ok(String)` containing the name of the recovered entry if successful.
 * * `Err` if there was an error during the recovery process.
 */
// Recovery only restores a recorded original into an empty destination. It never
// deletes a backup or an entry created by another process.
fn anchored_directory(directory: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}/.", directory.as_raw_fd()))
}

fn recover_workspace(
    parent: &Path,
    directory: &File,
    workspace_name: &std::ffi::OsStr,
    target_names: Option<&std::collections::HashSet<&std::ffi::OsStr>>,
    changed: &mut Vec<PathBuf>,
) -> io::Result<Option<String>> {
    let anchored_parent = anchored_directory(directory);
    let workspace = anchored_parent.join(workspace_name);
    let displayed_workspace = parent.join(workspace_name);
    let workspace_directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&workspace)?;
    let stat = workspace_directory.metadata()?;
    if stat.uid() != unsafe { libc::geteuid() } || stat.mode() & 0o077 != 0 {
        return Err(io::Error::other("Untrusted copy recovery folder"));
    }
    let anchored_workspace = anchored_directory(&workspace_directory);
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(anchored_workspace.join("journal.json"))
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > 65_536 {
        return Err(io::Error::other("Invalid copy recovery journal"));
    }
    let mut record: RecoveryRecord = serde_json::from_reader(file.take(65_537))?;
    let name = Path::new(&record.name);
    if name.file_name() != Some(name.as_os_str()) || record.parent != identity(&anchored_parent)? {
        return Err(io::Error::other("Invalid copy recovery destination"));
    }
    if target_names.is_some_and(|names| !names.contains(name.as_os_str())) {
        return Ok(None);
    }
    let workspace_identity = identity(&anchored_workspace)?;
    if record
        .workspace
        .as_ref()
        .is_some_and(|expected| expected != &workspace_identity)
        || identity(&workspace)? != workspace_identity
        || identity(&fs::canonicalize(parent)?)? != record.parent
    {
        return Err(io::Error::other(
            "Copy recovery directory changed; files retained",
        ));
    }
    let destination = anchored_parent.join(name);
    let original = anchored_workspace.join("original");
    if !exists(&original)? {
        return Ok(Some(format!(
            "Copy recovery files retained at {}",
            displayed_workspace.display()
        )));
    }
    if identity(&original)? != record.original {
        return Err(io::Error::other(
            "Copy recovery original changed; files retained",
        ));
    }
    if !record.committed && !exists(&destination)? {
        crate::common::libfs::rename_noreplace(&original, &destination)?;
        changed.push(parent.join(name));
        #[cfg(test)]
        crash_checkpoint("recovery_restored");
        workspace_directory.sync_all()?;
        directory.sync_all()?;
        return Ok(Some(format!(
            "Restored previous destination: {}",
            parent.join(name).display()
        )));
    }
    if !record.committed && exists(&destination)? && identity(&destination)? == record.replacement {
        record.committed = true;
        record.workspace = Some(workspace_identity);
        write_record(&anchored_workspace, &record)?;
        #[cfg(test)]
        crash_checkpoint("committed_journal");
    }
    Ok(Some(format!(
        "Previous destination retained at {}",
        displayed_workspace.join("original").display()
    )))
}

/**
 * Recovers all copy recovery directories within the given parent directory.
 *
 * # Arguments
 * * `parent` - The path to the parent directory containing potential recovery directories.
 * * `flag` - An atomic boolean flag to indicate cancellation.
 *
 * # Returns
 * * `Ok(Vec<String>)` containing messages about the recovery process.
 * * `Err` if there was an error during the recovery process.
 */
pub(super) fn recover_directory(
    parent: &Path,
    directory: &File,
    flag: &AtomicBool,
    target_names: Option<&std::collections::HashSet<&std::ffi::OsStr>>,
    changed: &mut Vec<PathBuf>,
) -> io::Result<Vec<String>> {
    let mut messages = Vec::new();
    let mut inspected = 0;
    for entry in fs::read_dir(anchored_directory(directory))? {
        cancelled(flag)?;
        let entry = entry?;
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(".efm-copy-")
        {
            continue;
        }
        if !entry.file_type()?.is_dir() {
            continue;
        }
        inspected += 1;
        if inspected > 1000 {
            return Err(io::Error::other(
                "Too many copy recovery folders; review retained files before copying",
            ));
        }
        match recover_workspace(parent, directory, &entry.file_name(), target_names, changed) {
            Ok(Some(message)) => messages.push(message),
            Ok(None) => {}
            Err(error) => messages.push(format!(
                "Recovery needs review at {}: {error}",
                parent.join(entry.file_name()).display()
            )),
        }
    }
    Ok(messages)
}

/**
 * Checks if the copy operation has been cancelled.
 *
 * # Arguments
 * * `flag` - An atomic boolean flag indicating cancellation.
 *
 * # Returns
 * * `Ok(())` if the operation has not been cancelled.
 * * `Err` with `io::ErrorKind::Interrupted` if the operation has been cancelled.
 */
fn cancelled(flag: &AtomicBool) -> io::Result<()> {
    if flag.load(Ordering::Acquire) {
        Err(io::Error::new(io::ErrorKind::Interrupted, "Copy cancelled"))
    } else {
        Ok(())
    }
}

/**
 * Checks if the `child` path is contained within the `parent` path.
 *
 * # Arguments
 * * `parent` - The parent directory path.
 * * `child` - The child path to check.
 *
 * # Returns
 * * `true` if the child is the same as the parent or is contained within the parent.
 * * `false` otherwise.
 */
fn contains(parent: &Path, child: &Path) -> bool {
    child == parent || child.strip_prefix(parent).is_ok()
}

/**
 * Generates a unique copy destination path for the given source and destination.
 *
 * # Arguments
 * * `source` - The source file or directory path.
 * * `destination` - The destination directory path.
 *
 * # Returns
 * * `Ok(PathBuf)` containing a unique destination path.
 * * `Err` if a unique destination could not be determined.
 */
fn unique_copy_destination(source: &Path, destination: &Path) -> io::Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Source has no file name"))?;
    let candidate = destination.join(name);
    if source.parent() != Some(destination) || !exists(&candidate)? {
        return Ok(candidate);
    }
    let name_path = Path::new(name);
    let stem = name_path.file_stem().unwrap_or(name);
    let extension = name_path.extension();
    for index in 1..100_000 {
        let mut duplicate = stem.to_os_string();
        duplicate.push(format!(" (Copy {index})"));
        if let Some(extension) = extension {
            duplicate.push(".");
            duplicate.push(extension);
        }
        let candidate = destination.join(duplicate);
        if !exists(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available copy name",
    ))
}

pub fn planned_destinations(sources: &[String], destination: &Path) -> io::Result<Vec<PathBuf>> {
    let destination = destination.canonicalize()?;
    sources
        .iter()
        .map(|source| {
            let source = Path::new(source);
            let name = source
                .file_name()
                .ok_or_else(|| io::Error::other("Expected a source entry"))?;
            let parent = source.parent().unwrap().canonicalize()?;
            unique_copy_destination(&parent.join(name), &destination)
        })
        .collect()
}

/**
 * Creates a unique workspace directory within the given destination.
 *
 * # Arguments
 * * `destination` - The destination directory where the workspace should be created.
 *
 * # Returns
 * * `Ok(PathBuf)` containing the path to the created workspace.
 * * `Err` if a workspace could not be created.
 */
pub(super) fn create_workspace(destination: &Path) -> io::Result<(PathBuf, ActiveWorkspace)> {
    let parent = fs::metadata(destination)?;
    for _ in 0..1000 {
        let nonce = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
        let name = OsString::from(format!(".efm-copy-{}-{nonce}", std::process::id()));
        let workspace = destination.join(&name);
        // Register before creation so a concurrent refresh cannot see the staging folder.
        let active = ActiveWorkspace::register(parent.dev(), parent.ino(), name);
        match fs::DirBuilder::new().mode(0o700).create(&workspace) {
            Ok(()) => return Ok((workspace, active)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not reserve copy workspace",
    ))
}

type Versions = std::collections::HashMap<PathBuf, String>;

struct FileTransfer<'a> {
    approved: Versions,
    choices: crate::copy_result::MergeChoices,
    skipped: std::collections::HashSet<PathBuf>,
    local_metadata: bool,
    mtp: bool,
    count: usize,
    flag: &'a AtomicBool,
    progress: &'a mut dyn FnMut(TransferProgress),
    check_parent: &'a dyn Fn() -> io::Result<()>,
    created: bool,
}

impl FileTransfer<'_> {
    // Keep directory handles open so a renamed parent cannot redirect writes
    // into a different tree. Only the current leaf needs temporary storage.
    fn copy_entry(
        &mut self,
        source: &Path,
        target: &Path,
        relative: &Path,
        depth: usize,
    ) -> io::Result<()> {
        cancelled(self.flag)?;
        if depth > MAX_DEPTH || self.count >= MAX_ENTRIES {
            return Err(io::Error::other("Copy scan limit exceeded"));
        }
        let metadata = fs::symlink_metadata(source)?;
        self.count += 1;
        (self.progress)(TransferProgress::Entry(self.count));
        cancelled(self.flag)?;
        (self.check_parent)()?;
        if depth > 0 {
            if let Some(token) = self.approved.get(relative) {
                if !metadata.is_dir() || !fs::symlink_metadata(target)?.is_dir() {
                    let Some((expected, replace)) = self.choices.get(relative) else {
                        return Err(io::Error::other(
                            "New conflict during merge. Review the folder again.",
                        ));
                    };
                    if token != expected || version(target)? != *expected {
                        return Err(io::Error::other("Destination changed during copy"));
                    }
                    if !replace {
                        self.skipped.insert(relative.to_owned());
                        return Ok(());
                    }
                    if metadata.is_dir() || fs::symlink_metadata(target)?.is_dir() {
                        return Err(io::Error::other(
                            "Cannot replace files with folders or folders with files",
                        ));
                    }
                }
            }
        }
        if metadata.is_dir() {
            let existing = self.approved.get(relative);
            if let Some(expected) = existing {
                if !fs::symlink_metadata(target)?.is_dir() || version(target)? != *expected {
                    return Err(io::Error::other("Destination changed during copy"));
                }
            } else {
                fs::DirBuilder::new()
                    .mode(if self.local_metadata { 0o700 } else { 0o777 })
                    .create(target)?;
                self.created = true;
            }
            let open_dir = |path: &Path| {
                OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(path)
            };
            let directory = open_dir(target)?;
            let input = open_dir(source)?;
            let output = anchored_directory(&directory);
            let input_path = anchored_directory(&input);
            for child in fs::read_dir(&input_path)? {
                let name = child?.file_name();
                if is_active_workspace(&input_path.join(&name)) {
                    self.skipped.insert(relative.join(&name));
                    continue;
                }
                self.copy_entry(
                    &input_path.join(&name),
                    &output.join(&name),
                    &relative.join(&name),
                    depth + 1,
                )?;
            }
            if identity(target)? != identity(&output)?
                || identity(source)? != identity(&input_path)?
            {
                return Err(io::Error::other("Directory changed during copy"));
            }
            if self.local_metadata && !self.approved.contains_key(relative) {
                copy_user_xattrs(&input, &directory);
                directory.set_times(FileTimes::new().set_modified(metadata.modified()?))?;
                directory.set_permissions(metadata.permissions())?;
            }
            return directory.sync_all();
        }
        if !metadata.is_file() && !metadata.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Unsupported filesystem entry",
            ));
        }
        if self.mtp {
            // GVfs MTP may lose files on rename. Keep exclusive direct creation.
            if !metadata.is_file() {
                return Err(io::Error::other("Unsupported Android storage entry"));
            }
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)?;
            self.created = true;
            self.write_file(source, &mut output)?;
            return Ok(());
        }
        let parent = target.parent().unwrap();
        let mut builder = tempfile::Builder::new();
        builder.prefix(".efm-copy-").suffix(".tmp");
        let stat = fs::metadata(parent)?;
        let register = |path: &Path| {
            ActiveWorkspace::register(stat.dev(), stat.ino(), path.file_name().unwrap().into())
        };
        let _active;
        let temporary = if metadata.is_symlink() {
            let link = fs::read_link(source)?;
            let path = builder
                .make_in(parent, |path| std::os::unix::fs::symlink(&link, path))?
                .into_temp_path();
            _active = register(&path);
            path
        } else {
            let mut file = builder.tempfile_in(parent)?;
            _active = register(file.path());
            let before = file.as_file().metadata()?;
            let written = self.write_file(source, file.as_file_mut());
            let current = fs::symlink_metadata(file.path())?;
            if (before.dev(), before.ino()) != (current.dev(), current.ino()) {
                let _ = file.into_temp_path().keep();
                return Err(io::Error::other("Temporary file changed during copy"));
            }
            written?;
            file.into_temp_path()
        };
        let staged_version = version_with_policy(&temporary, !self.local_metadata)?;
        if !verify_entry(source, &temporary, self.flag)? {
            return Err(io::Error::other(
                "Source changed or copy verification failed",
            ));
        }
        cancelled(self.flag)?;
        (self.check_parent)()?;
        // A replacement can pass byte verification while referring to a different file.
        let current = fs::symlink_metadata(source)?;
        if (metadata.dev(), metadata.ino()) != (current.dev(), current.ino()) {
            return Err(io::Error::other("Source changed during copy"));
        }
        if version_with_policy(&temporary, !self.local_metadata)? != staged_version {
            let _ = temporary.keep();
            return Err(io::Error::other(
                "Temporary file changed during verification",
            ));
        }
        #[cfg(test)]
        crash_checkpoint("file_verified");
        if let Some(expected) = self.approved.get(relative) {
            if version(target)? != *expected || identity(source)? == identity(target)? {
                return Err(io::Error::other("Destination changed during copy"));
            }
            temporary.persist(target).map_err(|e| e.error)?;
        } else {
            crate::common::libfs::rename_noreplace(&temporary, target)?;
            // The name is free again. Do not unlink a later occupant on drop.
            let _ = temporary.keep();
        }
        #[cfg(test)]
        crash_checkpoint("file_published");
        self.created = true;
        Ok(())
    }

    fn write_file(&mut self, source: &Path, output: &mut File) -> io::Result<()> {
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(source)?;
        let metadata = input.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::other("Source changed during copy"));
        }
        crate::common::devices::check_write_space(output, metadata.len())?;
        let mut buffer = [0; 64 * 1024];
        loop {
            cancelled(self.flag)?;
            let length = input.read(&mut buffer)?;
            if length == 0 {
                break;
            }
            output.write_all(&buffer[..length])?;
            (self.progress)(TransferProgress::Written(length as u64));
        }
        if self.local_metadata {
            copy_user_xattrs(&input, output);
            output.set_times(FileTimes::new().set_modified(metadata.modified()?))?;
            output.set_permissions(metadata.permissions())?;
        }
        output.sync_all()
    }
}

fn copy_user_xattrs(source: &File, destination: &File) {
    use rustix::fs::{
        fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fsetxattr, XattrFlags,
    };
    use std::os::unix::ffi::OsStrExt;

    // GIO treats metadata that cannot be copied as best effort.
    let Ok(size @ 1..=65536) = flistxattr_query(source) else {
        return;
    };
    let mut names = vec![0; size];
    let Ok(length) = flistxattr(source, names.as_mut_slice()) else {
        return;
    };
    for name in names[..length]
        .split(|byte| *byte == 0)
        .filter(|name| name.starts_with(b"user."))
    {
        let name = std::ffi::OsStr::from_bytes(name);
        if let Ok(size @ 0..=65536) = fgetxattr_query(source, name) {
            let mut value = vec![0; size.max(1)];
            if let Ok(length) = fgetxattr(source, name, value.as_mut_slice()) {
                let _ = fsetxattr(destination, name, &value[..length], XattrFlags::empty());
            }
        }
    }
}

pub(crate) fn is_mtp_path(path: &Path) -> bool {
    path.strip_prefix(gio::glib::user_runtime_dir().join("gvfs"))
        .ok()
        .and_then(|path| path.components().next())
        .is_some_and(|mount| {
            mount
                .as_os_str()
                .as_encoded_bytes()
                .starts_with(b"mtp:host=")
        })
}

fn preserve_local_metadata(path: &Path) -> bool {
    !path.starts_with(gio::glib::user_runtime_dir().join("gvfs")) && !is_network_path(path)
}

fn is_network_path(path: &Path) -> bool {
    crate::common::devices::filesystem_type(path)
        .as_deref()
        .is_some_and(crate::common::devices::network_filesystem)
}

/**
 * Compares two files for equality.
 *
 * # Arguments
 * * `left` - The path to the first file.
 * * `right` - The path to the second file.
 * * `flag` - An atomic boolean flag indicating cancellation.
 *
 * # Returns
 * * `Ok(true)` if the files are equal.
 * * `Ok(false)` if the files are not equal.
 * * `Err` if there was an error during comparison.
 */
fn files_equal(left: &Path, right: &Path, flag: &AtomicBool) -> io::Result<bool> {
    let open = |path| {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    };
    let mut left = open(left)?;
    let mut right = open(right)?;
    if !left.metadata()?.is_file() || !right.metadata()?.is_file() {
        return Ok(false);
    }
    let mut left_buffer = [0; 64 * 1024];
    let mut right_buffer = [0; 64 * 1024];
    loop {
        cancelled(flag)?;
        let left_count = left.read(&mut left_buffer)?;
        let right_count = right.read(&mut right_buffer)?;
        if left_count != right_count || left_buffer[..left_count] != right_buffer[..right_count] {
            return Ok(false);
        }
        if left_count == 0 {
            return Ok(true);
        }
    }
}

/**
 * Verifies that a staged copy of a source entry matches the original.
 *
 * # Arguments
 * * `source` - The path to the source entry.
 * * `staged` - The path to the staged copy.
 * * `flag` - An atomic boolean flag indicating cancellation.
 *
 * # Returns
 * * `Ok(true)` if the staged copy matches the source.
 * * `Ok(false)` if the staged copy does not match the source.
 * * `Err` if there was an error during verification.
 */
fn verify_entry(source: &Path, staged: &Path, flag: &AtomicBool) -> io::Result<bool> {
    verify_merged(source, staged, flag, Path::new(""), &Default::default())
}

fn verify_merged(
    source: &Path,
    staged: &Path,
    flag: &AtomicBool,
    relative: &Path,
    skipped: &std::collections::HashSet<PathBuf>,
) -> io::Result<bool> {
    cancelled(flag)?;
    let source_metadata = fs::symlink_metadata(source)?;
    let staged_metadata = fs::symlink_metadata(staged)?;
    if source_metadata.file_type().is_symlink() {
        return Ok(staged_metadata.file_type().is_symlink()
            && fs::read_link(source)? == fs::read_link(staged)?);
    }
    if source_metadata.is_file() {
        return Ok(staged_metadata.is_file()
            && source_metadata.len() == staged_metadata.len()
            && files_equal(source, staged, flag)?);
    }
    if !source_metadata.is_dir() || !staged_metadata.is_dir() {
        return Ok(false);
    }
    let source_names = fs::read_dir(source)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    // Destination-only children survive an approved folder overwrite.
    for name in source_names {
        let child = relative.join(&name);
        if skipped.contains(&child) {
            continue;
        }
        if !verify_merged(
            &source.join(&name),
            &staged.join(&name),
            flag,
            &child,
            skipped,
        )? {
            return Ok(false);
        }
    }
    Ok(true)
}

/**
 * Captures the paths and versions of entries in a transfer tree.
 *
 * # Arguments
 * * `path` - The path to the source directory.
 * * `flag` - An atomic boolean flag indicating cancellation.
 *
 * # Returns
 * * `Ok(Vec<(PathBuf, String)>)` containing the paths and versions of the entries.
 * * `Err` if there was an error during snapshot generation.
 */
fn tree_snapshot(
    path: &Path,
    flag: &AtomicBool,
    ignore_remote_timestamps: bool,
) -> io::Result<Vec<(PathBuf, String)>> {
    fn visit(
        path: &Path,
        depth: usize,
        result: &mut Vec<(PathBuf, String)>,
        flag: &AtomicBool,
        ignore_remote_timestamps: bool,
    ) -> io::Result<()> {
        cancelled(flag)?;
        if depth > MAX_DEPTH || result.len() >= MAX_ENTRIES {
            return Err(io::Error::other("Transfer tree scan limit exceeded"));
        }
        result.push((
            path.to_owned(),
            version_with_policy(path, ignore_remote_timestamps)?,
        ));
        if fs::symlink_metadata(path)?.is_dir() {
            let mut children = fs::read_dir(path)?
                .take(MAX_ENTRIES - result.len() + 1)
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()?;
            children.sort();
            for child in children {
                visit(&child, depth + 1, result, flag, ignore_remote_timestamps)?;
            }
        }
        Ok(())
    }
    let mut result = Vec::new();
    visit(path, 0, &mut result, flag, ignore_remote_timestamps)?;
    Ok(result)
}

pub(super) fn overwrite_version(path: &Path, flag: &AtomicBool) -> io::Result<String> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return version(path);
    }
    overwrite_tree_version(path, &tree_snapshot(path, flag, false)?)
}

fn overwrite_tree_version(path: &Path, snapshot: &[(PathBuf, String)]) -> io::Result<String> {
    // Conflict tokens expire with the copy dialog. Recovery journals use inode
    // identity separately so they remain readable across application updates.
    let mut stamp = DefaultHasher::new();
    for (entry, version) in snapshot {
        entry
            .strip_prefix(path)
            .map_err(io::Error::other)?
            .hash(&mut stamp);
        version.hash(&mut stamp);
    }
    Ok(format!("tree:{:016x}", stamp.finish()))
}

struct PendingMove {
    requested_source: String,
    source: PathBuf,
    target: PathBuf,
    cleanup: super::delete_worker::DeletePlan,
    snapshot: Vec<(PathBuf, String)>,
    destination_versions: Versions,
    destination_directory: PathBuf,
    parent_identity: String,
    source_is_network: bool,
    count: usize,
}

impl PendingMove {
    fn verify(&self, flag: &AtomicBool) -> io::Result<()> {
        if identity(&self.destination_directory)? != self.parent_identity
            || self.snapshot != tree_snapshot(&self.source, flag, self.source_is_network)?
            || !verify_entry(&self.source, &self.target, flag)?
            || self.destination_versions
                != tree_snapshot(&self.target, flag, false)?
                    .into_iter()
                    .collect::<Versions>()
        {
            return Err(io::Error::other(
                "Move verification failed; sources retained",
            ));
        }
        Ok(())
    }

    fn remove(
        self,
        flag: &AtomicBool,
        review_sources: &mut Vec<String>,
        progress: &mut impl FnMut(TransferProgress),
    ) -> io::Result<()> {
        let Self {
            requested_source,
            source,
            target,
            cleanup,
            snapshot,
            destination_versions,
            destination_directory,
            parent_identity,
            source_is_network,
            count,
        } = self;
        let source_is_mtp = is_mtp_path(&source);
        let versions: Versions = snapshot.into_iter().collect();
        let removed = cleanup.execute_checked(
            flag,
            |removed, _| {
                progress(TransferProgress::Entry(count + removed));
                #[cfg(test)]
                crash_checkpoint("cleanup_entry_removed");
            },
            &|path, staged_source, kind| {
                let relative = path.strip_prefix(&source).map_err(io::Error::other)?;
                let item_target = if relative.as_os_str().is_empty() {
                    target.clone()
                } else {
                    target.join(relative)
                };
                let expected_target = destination_versions.get(&item_target);
                let file = kind != rustix::fs::FileType::Directory;
                // Before isolation, a source file must still match its snapshot.
                // After isolation, compare the actual entry that will be removed.
                // Rename changes ctime, so capture a fresh version for that comparison.
                if identity(&destination_directory)? != parent_identity
                    || destination_versions.get(&target) != Some(&version(&target)?)
                    || expected_target != Some(&version(&item_target)?)
                {
                    return Err(io::Error::other(
                        "Source or destination changed during move cleanup; source retained",
                    ));
                }
                if file {
                    let unchanged = if staged_source == path {
                        let source_version = version_with_policy(path, source_is_network)?;
                        versions.get(path) == Some(&source_version)
                            && (!source_is_mtp
                                || (verify_entry(path, &item_target, flag)?
                                    && source_version
                                        == version_with_policy(path, source_is_network)?
                                    && expected_target == Some(&version(&item_target)?)))
                    } else {
                        let source_version = version_with_policy(staged_source, source_is_network)?;
                        verify_entry(staged_source, &item_target, flag)?
                            && source_version
                                == version_with_policy(staged_source, source_is_network)?
                            && expected_target == Some(&version(&item_target)?)
                    };
                    if !unchanged {
                        return Err(io::Error::other(
                            "Source or destination changed during move cleanup; source retained",
                        ));
                    }
                }
                Ok(())
            },
        );
        if removed.removed > 0 || !removed.failures.is_empty() {
            review_sources.push(requested_source);
        }
        if removed.cancelled {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Move cleanup cancelled; destination retained",
            ));
        }
        if let Some(failure) = removed.failures.first() {
            return Err(io::Error::other(format!(
                "Destination committed; source cleanup incomplete: {}",
                failure.message
            )));
        }
        if !source_is_mtp {
            File::open(source.parent().unwrap())?.sync_all()?;
        }

        Ok(())
    }
}

fn copy_one(
    source: &Path,
    destination_directory: &Path,
    locked_directory: &File,
    planned: Option<&Path>,
    overwrite: Option<&CopyConflict>,
    move_sources: bool,
    pending: &mut Vec<PendingMove>,
    changed: &mut Vec<PathBuf>,
    flag: &AtomicBool,
    progress: &mut impl FnMut(TransferProgress),
) -> io::Result<PathBuf> {
    cancelled(flag)?;
    let requested_source = source.to_string_lossy().into_owned();
    let source = source
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Source has no parent"))?
        .canonicalize()?
        .join(source.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Source has no file name")
        })?);
    let source_metadata = fs::symlink_metadata(&source)?;
    let destination_directory = destination_directory.canonicalize()?;
    if identity(&destination_directory)? != identity(&anchored_directory(locked_directory))? {
        return Err(io::Error::other("Copy destination directory changed"));
    }
    if !destination_directory.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Copy destination is not a directory",
        ));
    }
    let mtp = is_mtp_path(&destination_directory);
    if mtp
        && destination_directory.parent()
            == Some(gio::glib::user_runtime_dir().join("gvfs").as_path())
    {
        return Err(io::Error::other(
            "Open Internal storage or an SD card on the phone before pasting.",
        ));
    }
    if mtp && (move_sources || overwrite.is_some()) {
        return Err(io::Error::other(
            "Android storage supports copying to new names. Copy the source or choose Keep.",
        ));
    }
    if move_sources && source.parent() == Some(destination_directory.as_path()) {
        return Err(io::Error::other(
            "Source is already in the destination directory",
        ));
    }
    let source_is_network = is_network_path(&source);
    let destination = match planned {
        Some(path) if path.parent() == Some(destination_directory.as_path()) => path.to_owned(),
        Some(_) => return Err(io::Error::other("Copy destination directory changed")),
        None => unique_copy_destination(&source, &destination_directory)?,
    };
    let snapshot = if move_sources {
        Some(tree_snapshot(&source, flag, source_is_network)?)
    } else {
        None
    };
    let cleanup = if move_sources {
        Some(super::delete_worker::scan(
            source.parent().unwrap(),
            &[source
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| io::Error::other("Unsupported source name"))?
                .to_owned()],
            flag,
            |_| {},
        )?)
    } else {
        None
    };
    if source_metadata.is_dir() && contains(&source, &destination) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Cannot copy a folder into itself",
        ));
    }
    if let Some(choice) = overwrite {
        if Path::new(&choice.destination) != destination || source == destination {
            return Err(io::Error::other("Copy conflict destination changed"));
        }
        if overwrite_version(&destination, flag)? != choice.expected {
            return Err(io::Error::other(
                "Destination changed since the conflict was shown; paste again to review it",
            ));
        }
        if identity(&source)? == identity(&destination)?
            || (fs::symlink_metadata(&destination)?.is_dir() && contains(&destination, &source))
        {
            return Err(io::Error::other(
                "Cannot overwrite the source or a folder containing it",
            ));
        }
    } else if exists(&destination)? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            destination.to_string_lossy().into_owned(),
        ));
    }
    let parent = anchored_directory(locked_directory);
    let target = parent.join(destination.file_name().unwrap());
    let parent_identity = identity(&parent)?;
    let check_parent = || {
        if identity(&destination_directory)? != parent_identity {
            return Err(io::Error::other("Copy destination directory changed"));
        }
        Ok(())
    };
    let mut approved = Versions::new();
    if let Some(choice) = overwrite {
        let snapshot = tree_snapshot(&target, flag, false)?;
        let directory = fs::symlink_metadata(&target)?.is_dir();
        let actual = if directory {
            overwrite_tree_version(&target, &snapshot)?
        } else {
            snapshot[0].1.clone()
        };
        if actual != choice.expected || directory != source_metadata.is_dir() {
            return Err(io::Error::other(
                "Destination changed or incompatible entry types",
            ));
        }
        for (path, token) in snapshot {
            approved.insert(
                path.strip_prefix(&target)
                    .map_err(io::Error::other)?
                    .to_owned(),
                token,
            );
        }
    }
    let choices = match overwrite {
        Some(choice) if source_metadata.is_dir() => choice.merge_choices()?,
        _ => Default::default(),
    };
    let mut transfer = FileTransfer {
        approved,
        choices,
        skipped: Default::default(),
        local_metadata: preserve_local_metadata(&destination_directory),
        mtp,
        count: 0,
        flag,
        progress,
        check_parent: &check_parent,
        created: false,
    };
    let copied = transfer.copy_entry(&source, &target, Path::new(""), 0);
    if transfer.created {
        changed.push(destination.clone());
    }
    if let Err(error) = copied {
        if error.kind() == io::ErrorKind::AlreadyExists
            && !transfer.created
            && overwrite.is_none()
            && exists(&target)?
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                destination.to_string_lossy().into_owned(),
            ));
        }
        if error.kind() == io::ErrorKind::Interrupted {
            return Err(error);
        }
        return Err(io::Error::other(format!(
            "{error}. Check {}",
            destination.display()
        )));
    }
    check_parent()?;
    locked_directory.sync_all()?;
    #[cfg(test)]
    crash_checkpoint("destination_committed");
    if move_sources && !transfer.skipped.is_empty() {
        return Err(io::Error::other(
            "Some merge conflicts were skipped. Copies were kept and move sources retained.",
        ));
    }
    if let (Some(cleanup), Some(snapshot)) = (cleanup, snapshot) {
        let count = transfer.count;
        pending.push(PendingMove {
            requested_source,
            source,
            target: target.clone(),
            destination_directory,
            parent_identity,
            cleanup,
            snapshot,
            source_is_network,
            count,
            destination_versions: tree_snapshot(&target, flag, false)?.into_iter().collect(),
        });
    } else if !verify_merged(&source, &target, flag, Path::new(""), &transfer.skipped)? {
        return Err(io::Error::other("Published copy could not be verified"));
    }
    Ok(destination)
}

/**
 * Copies multiple files or directories to the specified destination directory.
 *
 * # Arguments
 * * `sources` - A slice of strings representing the paths to the source files or directories.
 * * `destination` - The path to the destination directory.
 * * `flag` - An atomic boolean flag indicating cancellation.
 * * `progress` - A progress callback function.
 *
 * # Returns
 * * `CopyResult` containing the results of the copy operation.
 */
#[cfg(test)]
pub fn copy(
    sources: &[String],
    destination: &Path,
    flag: &AtomicBool,
    progress: impl FnMut(usize),
) -> CopyResult {
    copy_with_overwrites(sources, destination, &[], flag, progress)
}

/**
 * Copies multiple files or directories to the specified destination directory, with support for handling overwrites.
 *
 * # Arguments
 * * `sources` - A slice of strings representing the paths to the source files or directories.
 * * `destination` - The path to the destination directory.
 * * `overwrites` - A slice of `CopyConflict` indicating how to handle conflicts.
 * * `flag` - An atomic boolean flag indicating cancellation.
 * * `progress` - A progress callback function.
 *
 * # Returns
 * * `CopyResult` containing the results of the copy operation.
 */
#[cfg(test)]
pub fn copy_with_overwrites(
    sources: &[String],
    destination: &Path,
    overwrites: &[CopyConflict],
    flag: &AtomicBool,
    progress: impl FnMut(usize),
) -> CopyResult {
    transfer(sources, destination, overwrites, false, flag, progress)
}

pub enum TransferProgress {
    Estimate { bytes: u64, entries: usize },
    Written(u64),
    Entry(usize),
}

fn estimate_transfer(sources: &[String], flag: &AtomicBool) -> (Vec<Option<u64>>, usize) {
    fn visit(
        path: &Path,
        depth: usize,
        flag: &AtomicBool,
        bytes: &mut u64,
        entries: &mut usize,
    ) -> io::Result<()> {
        cancelled(flag)?;
        if depth > 0 && is_active_workspace(path) {
            return Ok(());
        }
        if depth > MAX_DEPTH || *entries >= MAX_ENTRIES {
            return Err(io::Error::other("Copy size scan limit exceeded"));
        }
        let metadata = fs::symlink_metadata(path)?;
        *entries += 1;
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                visit(&entry?.path(), depth + 1, flag, bytes, entries)?;
            }
        } else if metadata.is_file() {
            *bytes = bytes.saturating_add(metadata.len());
        }
        Ok(())
    }

    let mut sizes = Vec::with_capacity(sources.len());
    let mut entries = 0;
    for source in sources {
        let mut bytes = 0;
        sizes.push(
            visit(Path::new(source), 0, flag, &mut bytes, &mut entries)
                .ok()
                .map(|()| bytes),
        );
    }
    (sizes, entries)
}

#[cfg(test)]
pub fn transfer(
    sources: &[String],
    destination: &Path,
    overwrites: &[CopyConflict],
    move_sources: bool,
    flag: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> CopyResult {
    transfer_with_progress(
        sources,
        destination,
        None,
        overwrites,
        move_sources,
        flag,
        |event| {
            if let TransferProgress::Entry(count) = event {
                progress(count);
            }
        },
    )
}

// Only rename a fully planned local selection. A mixed batch must finish
// copying and verifying every entry before any source is removed.
fn try_local_move(
    sources: &[String],
    targets: &[PathBuf],
    directory: &File,
    flag: &AtomicBool,
    result: &mut CopyResult,
    progress: &mut impl FnMut(TransferProgress),
) -> bool {
    let Some(parent) = targets.first().and_then(|path| path.parent()) else {
        return false;
    };
    let anchored = anchored_directory(directory);
    let Ok(metadata) = directory.metadata() else {
        return false;
    };
    if !matches!(
        crate::common::devices::filesystem_type(parent).as_deref(),
        Some("ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "tmpfs" | "f2fs" | "zfs" | "overlay")
    ) {
        return false;
    }
    let mut planned = Vec::with_capacity(sources.len());
    let mut names = std::collections::HashSet::new();
    for (source, target) in sources.iter().zip(targets) {
        if flag.load(Ordering::Acquire) {
            result.cancelled = true;
            return true;
        }
        let source = Path::new(source);
        let (Some(name), Some(from)) = (source.file_name(), source.parent()) else {
            return false;
        };
        let Ok(from) = from.canonicalize() else {
            return false;
        };
        let path = from.join(name);
        let Ok(stat) = fs::symlink_metadata(&path) else {
            return false;
        };
        if stat.dev() != metadata.dev()
            || from == parent
            || parent.starts_with(&path)
            || target != &parent.join(name)
            || !names.insert(name)
            || !matches!(exists(target), Ok(false))
        {
            return false;
        }
        planned.push((path, stat.ino(), anchored.join(name)));
    }

    progress(TransferProgress::Estimate {
        bytes: 0,
        entries: planned.len(),
    });
    for (index, (path, inode, target)) in planned.into_iter().enumerate() {
        if flag.load(Ordering::Acquire) {
            result.cancelled = true;
            break;
        }
        let rename = || -> io::Result<()> {
            let source_parent = File::open(path.parent().unwrap())?;
            let source = anchored_directory(&source_parent).join(path.file_name().unwrap());
            let stat = fs::symlink_metadata(&source)?;
            if stat.dev() != metadata.dev()
                || stat.ino() != inode
                || identity(parent)? != identity(&anchored)?
            {
                return Err(io::Error::other("Move source or destination changed"));
            }
            cancelled(flag)?;
            crate::common::libfs::rename_noreplace(&source, &target)
        };
        if let Err(error) = rename() {
            if error.kind() == io::ErrorKind::Interrupted && flag.load(Ordering::Acquire) {
                result.cancelled = true;
                break;
            }
            // Restart through normal conflict handling or verified copy only
            // while the entire selection is still at its original location.
            if index == 0
                && matches!(
                    error.raw_os_error(),
                    Some(
                        libc::EXDEV | libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL | libc::EEXIST
                    )
                )
            {
                return false;
            }
            result.failures.push(CopyFailure {
                source: sources[index].clone(),
                message: error.to_string(),
            });
            break;
        }
        result
            .completed
            .push(targets[index].to_string_lossy().into_owned());
        result.changed_destinations.push(targets[index].clone());
        result.moved_sources.push(sources[index].clone());
        progress(TransferProgress::Entry(index + 1));
    }
    true
}

pub(super) struct DestinationLock(pub(super) File);

impl Drop for DestinationLock {
    fn drop(&mut self) {
        // A forked child can retain the open file description until exec.
        // Release the flock explicitly so closing our fd is enough to proceed.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

pub(super) fn lock_destination(destination: &Path) -> io::Result<DestinationLock> {
    // Share the destination lock with copy and recovery.
    let directory = File::open(destination)?;
    if unsafe { libc::flock(directory.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::other(
            "Destination is busy with another copy or recovery",
        ));
    }
    Ok(DestinationLock(directory))
}

/**
 * Transfers multiple files or directories to the specified destination directory, with support for handling overwrites and moving sources.
 *
 * # Arguments
 * * `sources` - A slice of strings representing the paths to the source files or directories.
 * * `destination` - The path to the destination directory.
 * * `overwrites` - A slice of `CopyConflict` indicating how to handle conflicts.
 * * `move_sources` - A boolean indicating whether to move the sources instead of copying.
 * * `flag` - An atomic boolean flag indicating cancellation.
 * * `progress` - A progress callback function.
 *
 * # Returns
 * * `CopyResult` containing the results of the transfer operation.
 */
pub fn transfer_with_progress(
    sources: &[String],
    destination: &Path,
    destinations: Option<&[PathBuf]>,
    overwrites: &[CopyConflict],
    move_sources: bool,
    flag: &AtomicBool,
    mut progress: impl FnMut(TransferProgress),
) -> CopyResult {
    let mut result = CopyResult::default();
    // ponytail: one advisory lock per destination directory; per-entry locking
    // can replace this if concurrent transfers into one directory are needed.
    let guard = (|| {
        let lock = lock_destination(destination)?;
        if let Some(paths) = destinations {
            let actual = destination.canonicalize()?;
            if paths.len() != sources.len()
                || paths
                    .iter()
                    .any(|path| path.parent() != Some(actual.as_path()))
            {
                return Err(io::Error::other("Copy destination directory changed"));
            }
        }
        let target_names =
            destinations.map(|paths| paths.iter().filter_map(|path| path.file_name()).collect());
        result.recovery = recover_directory(
            destination,
            &lock.0,
            flag,
            target_names.as_ref(),
            &mut result.changed_destinations,
        )?;
        Ok::<_, io::Error>(lock)
    })();
    let lock = match guard {
        Ok(guard) => guard,
        Err(error) => {
            result.cancelled =
                error.kind() == io::ErrorKind::Interrupted && flag.load(Ordering::Acquire);
            result.failures.push(CopyFailure {
                source: destination.to_string_lossy().into_owned(),
                message: error.to_string(),
            });
            return result;
        }
    };
    if move_sources
        && overwrites.is_empty()
        && result.defer_move_conflicts(
            sources,
            destination,
            flag,
            |path| {
                if exists(path)? {
                    overwrite_version(path, flag).map(Some)
                } else {
                    Ok(None)
                }
            },
            version,
        )
    {
        return result;
    }
    if move_sources && overwrites.is_empty() {
        if let Some(targets) = destinations {
            if try_local_move(sources, targets, &lock.0, flag, &mut result, &mut progress) {
                return result;
            }
        }
    }
    let (sizes, entries) = estimate_transfer(sources, flag);
    if let Some(bytes) = sizes.iter().try_fold(0u64, |total, size| {
        size.map(|bytes| total.saturating_add(bytes))
    }) {
        // The old file stays allocated until publication. Count each incoming
        // file in full, then credit only blocks that replacing it could free.
        // Recheck actual capacity on every write (open handles, snapshots).
        let mut growth = 0i128;
        let mut peak = 0u64;
        for (index, source) in sources.iter().enumerate() {
            let Some(name) = Path::new(source).file_name() else {
                continue;
            };
            let target =
                destinations.map_or_else(|| destination.join(name), |paths| paths[index].clone());
            let credit = match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
                Ok(old)
                    if old.is_file()
                        && overwrites.iter().any(|choice| {
                            choice.source == *source && Path::new(&choice.destination) == target
                        }) =>
                {
                    if old.nlink() == 1 {
                        old.blocks().saturating_mul(512)
                    } else {
                        0
                    }
                }
                // Merges can skip nested files. Check each leaf as it is written.
                _ => continue,
            };
            growth += i128::from(sizes[index].unwrap());
            peak = peak.max(growth.clamp(0, u64::MAX as i128) as u64);
            growth -= i128::from(credit);
        }
        if let Err(error) = crate::common::devices::check_write_space(&lock.0, peak) {
            result.failures.push(CopyFailure {
                source: destination.to_string_lossy().into_owned(),
                message: error.to_string(),
            });
            return result;
        }
        progress(TransferProgress::Estimate { bytes, entries });
    }
    let mut pending = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        if flag.load(Ordering::Acquire) {
            result.cancelled = true;
            break;
        }
        let overwrite = overwrites
            .iter()
            .find(|choice| choice.rename.is_none() && &choice.source == source);
        match copy_one(
            Path::new(source),
            destination,
            &lock.0,
            destinations.map(|paths| paths[index].as_path()),
            overwrite,
            move_sources,
            &mut pending,
            &mut result.changed_destinations,
            flag,
            &mut progress,
        ) {
            Ok(path) => {
                result.completed.push(path.to_string_lossy().into_owned());
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let destination = error.to_string();
                match overwrite_version(Path::new(&destination), flag).and_then(|token| {
                    CopyConflict::inspect(source, Path::new(&destination), token, flag, version)
                }) {
                    Ok(conflict) => result.conflicts.push(conflict),
                    Err(error)
                        if error.kind() == io::ErrorKind::Interrupted
                            && flag.load(Ordering::Acquire) =>
                    {
                        result.cancelled = true;
                        break;
                    }
                    Err(error) => result.failures.push(CopyFailure {
                        source: source.clone(),
                        message: format!("Could not inspect the conflicting destination: {error}"),
                    }),
                }
            }
            Err(error)
                if error.kind() == io::ErrorKind::Interrupted && flag.load(Ordering::Acquire) =>
            {
                result.cancelled = true;
                break;
            }
            Err(error) => result.failures.push(CopyFailure {
                source: source.clone(),
                message: error.to_string(),
            }),
        }
    }
    if !pending.is_empty() {
        // No source cleanup until every selection has been published and rechecked.
        if result.failures.is_empty() && result.conflicts.is_empty() && !result.cancelled {
            for item in &pending {
                if let Err(error) = item.verify(flag) {
                    result.cancelled = flag.load(Ordering::Acquire);
                    if !result.cancelled {
                        result.failures.push(CopyFailure {
                            source: item.requested_source.clone(),
                            message: error.to_string(),
                        });
                    }
                    break;
                }
            }
        }
        if result.failures.is_empty() && result.conflicts.is_empty() && !result.cancelled {
            for item in pending {
                let source = item.requested_source.clone();
                match item.remove(flag, &mut result.review_sources, &mut progress) {
                    Ok(()) => result.moved_sources.push(source),
                    Err(error) => {
                        result.cancelled = flag.load(Ordering::Acquire);
                        if !result.cancelled {
                            result.failures.push(CopyFailure {
                                source,
                                message: error.to_string(),
                            });
                        }
                        break;
                    }
                }
            }
        } else {
            result.recovery.push(
                "Move incomplete. All sources were kept. Check the copied items before retrying."
                    .into(),
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{copy, copy_with_overwrites, identity, write_record, RecoveryRecord};
    use std::fs;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct CleanupPath(std::path::PathBuf);

    impl Drop for CleanupPath {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("efm-tauri-copy-{name}-{nonce}"))
    }

    #[test]
    #[ignore = "requires a writable mounted SMB share; set SFM_SMB_TEST_DIR"]
    fn mounted_smb_copy_and_move_avoid_local_permission_metadata() {
        let share = std::path::PathBuf::from(std::env::var_os("SFM_SMB_TEST_DIR").unwrap());
        let filesystem = crate::common::devices::filesystem_type(&share).unwrap();
        assert!(crate::common::devices::network_filesystem(&filesystem));
        assert!(!super::preserve_local_metadata(&share));

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let remote = CleanupPath(share.join(format!(
            ".sfm-smb-transfer-test-{}-{nonce}",
            std::process::id()
        )));
        fs::create_dir(&remote.0).unwrap();
        let local = CleanupPath(fixture("smb-transfer"));
        fs::create_dir(&local.0).unwrap();
        let flag = AtomicBool::new(false);

        let copy_source = local.0.join("copy.txt");
        fs::write(&copy_source, b"copy to SMB").unwrap();
        let copied = super::transfer(
            &[copy_source.to_string_lossy().into_owned()],
            &remote.0,
            &[],
            false,
            &flag,
            |_| {},
        );
        assert!(
            copied.failures.is_empty(),
            "{:?}",
            copied
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert_eq!(fs::read(remote.0.join("copy.txt")).unwrap(), b"copy to SMB");
        assert_eq!(fs::read(&copy_source).unwrap(), b"copy to SMB");

        let cancelled_source = local.0.join("cancelled.txt");
        fs::write(&cancelled_source, vec![42; 128 * 1024]).unwrap();
        let cancelled = super::transfer_with_progress(
            &[cancelled_source.to_string_lossy().into_owned()],
            &remote.0,
            None,
            &[],
            false,
            &flag,
            |event| {
                if matches!(event, super::TransferProgress::Written(_)) {
                    flag.store(true, Ordering::Release);
                }
            },
        );
        assert!(cancelled.cancelled);
        assert!(cancelled.completed.is_empty());
        assert_eq!(fs::read(&cancelled_source).unwrap(), vec![42; 128 * 1024]);
        assert_eq!(fs::read_dir(&remote.0).unwrap().count(), 1);
        flag.store(false, Ordering::Release);

        let move_source = local.0.join("move-to-smb.txt");
        fs::write(&move_source, b"move to SMB").unwrap();
        let moved_to_share = super::transfer(
            &[move_source.to_string_lossy().into_owned()],
            &remote.0,
            &[],
            true,
            &flag,
            |_| {},
        );
        assert!(
            moved_to_share.failures.is_empty(),
            "{:?}",
            moved_to_share
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert!(!move_source.exists());
        let moved = remote.0.join("move-to-smb.txt");
        assert_eq!(fs::read(&moved).unwrap(), b"move to SMB");
        let existing = remote.0.join("copy.txt");
        let error = crate::common::libfs::rename_noreplace(&moved, &existing).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&existing).unwrap(), b"copy to SMB");
        assert_eq!(fs::read(&moved).unwrap(), b"move to SMB");
        let renamed = remote.0.join("renamed.txt");
        crate::common::libfs::rename_noreplace(&moved, &renamed).unwrap();
        assert!(!moved.exists());
        assert_eq!(fs::read(&renamed).unwrap(), b"move to SMB");

        let move_from_share = remote.0.join("move-from-smb.txt");
        fs::write(&move_from_share, b"move from SMB").unwrap();
        let moved_from_share = super::transfer(
            &[move_from_share.to_string_lossy().into_owned()],
            &local.0,
            &[],
            true,
            &flag,
            |_| {},
        );
        assert!(
            moved_from_share.failures.is_empty(),
            "{:?}",
            moved_from_share
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert!(!move_from_share.exists());
        assert_eq!(
            fs::read(local.0.join("move-from-smb.txt")).unwrap(),
            b"move from SMB"
        );

        let batch = ["first", "last"].map(|name| {
            let path = remote.0.join(name);
            fs::write(&path, name).unwrap();
            path.to_string_lossy().into_owned()
        });
        let failed =
            super::transfer_with_progress(&batch, &local.0, None, &[], true, &flag, |event| {
                if matches!(event, super::TransferProgress::Written(_))
                    && local.0.join("first").exists()
                {
                    fs::write(local.0.join("first"), "other").unwrap();
                }
            });
        assert!(failed.moved_sources.is_empty());
        assert_eq!(failed.failures.len(), 1);
        assert_eq!(fs::read(&batch[0]).unwrap(), b"first");
        assert_eq!(fs::read(&batch[1]).unwrap(), b"last");
        let conflicts = super::transfer(&batch, &local.0, &[], true, &flag, |_| {}).conflicts;
        assert_eq!(conflicts.len(), 2);
        let success = super::transfer(&batch, &local.0, &conflicts, true, &flag, |_| {});
        assert_eq!(success.moved_sources, batch);

        // Exercise sibling replacement and complete-batch cleanup in the other direction.
        let outbound =
            ["first", "last"].map(|name| local.0.join(name).to_string_lossy().into_owned());
        fs::write(remote.0.join("first"), "previous").unwrap();
        let review = super::transfer(&outbound, &remote.0, &[], true, &flag, |_| {});
        assert_eq!(review.conflicts.len(), 1);
        let moved = super::transfer(&outbound, &remote.0, &review.conflicts, true, &flag, |_| {});
        assert_eq!(
            moved.moved_sources,
            outbound,
            "{:?}",
            moved
                .failures
                .iter()
                .map(|f| &f.message)
                .collect::<Vec<_>>()
        );
        assert_eq!(fs::read(remote.0.join("first")).unwrap(), b"first");
        assert_eq!(fs::read(remote.0.join("last")).unwrap(), b"last");

        check_folder_merge(&local.0, &remote.0, false);
        let delete_source = remote.0.join("delete-from-smb.txt");
        fs::write(&delete_source, b"delete from SMB").unwrap();
        let deleted = crate::workers::delete_worker::scan(
            &remote.0,
            &["delete-from-smb.txt".to_owned()],
            &flag,
            |_| {},
        )
        .unwrap()
        .execute(&flag, |_, _| {});
        assert_eq!(deleted.removed, 1);
        assert!(
            deleted.failures.is_empty(),
            "{:?}",
            deleted
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert!(!delete_source.exists());
    }

    #[test]
    fn backup_excludes_only_registered_active_staging() {
        let root = CleanupPath(fixture("backup"));
        let source = root.0.join("source");
        let destination = root.0.join("destination");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        let (workspace, _active) = super::create_workspace(&source).unwrap();
        fs::write(workspace.join("partial"), "ignore").unwrap();
        fs::write(source.join(".efm-copy-personal"), "keep").unwrap();
        let sources = [source.to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        assert_eq!(super::estimate_transfer(&sources, &flag).0, [Some(4)]);
        let result = copy(&sources, &destination, &flag, |_| {});
        assert_eq!(result.completed.len(), 1);
        assert_eq!(
            fs::read(destination.join("source/.efm-copy-personal")).unwrap(),
            b"keep"
        );
        assert!(!destination
            .join("source")
            .join(workspace.file_name().unwrap())
            .exists());
    }

    #[test]
    fn active_staging_is_hidden_from_refresh_and_location_completion() {
        let root = fixture("staging-visibility");
        fs::create_dir_all(root.join(".efm-copy-personal")).unwrap();
        let (workspace, active) = super::create_workspace(&root).unwrap();
        assert!(workspace.is_dir());
        let path = root.to_str().unwrap();
        let names = || {
            crate::common::libfs::list_directory(path)
                .unwrap()
                .entries
                .into_iter()
                .map(|entry| entry.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(), [".efm-copy-personal"]);
        let suggestions =
            crate::common::libfs::complete_directories(&format!("{path}/.efm-copy-")).unwrap();
        assert!(suggestions
            .iter()
            .all(|path| !std::path::Path::new(path).starts_with(&workspace)));

        drop(active);
        assert!(names()
            .iter()
            .any(|name| workspace.file_name().unwrap() == name.as_str()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires a writable physical MTP mount"]
    fn move_and_delete_on_mtp_do_not_leave_staging_folders() {
        let storage =
            std::path::PathBuf::from(std::env::var_os("SFM_MTP_TEST_DESTINATION").unwrap());
        assert!(super::is_mtp_path(&storage));
        let destination = CleanupPath(fixture("mtp-move"));
        fs::create_dir(&destination.0).unwrap();
        let phone = storage.join(destination.0.file_name().unwrap());
        fs::create_dir(&phone).unwrap();
        fs::create_dir(phone.join("tree")).unwrap();
        fs::write(phone.join("tree/item"), b"move fixture").unwrap();
        fs::write(phone.join("delete"), b"delete fixture").unwrap();

        let flag = AtomicBool::new(false);
        let sources = [phone.join("tree").to_string_lossy().into_owned()];
        let result = super::transfer(&sources, &destination.0, &[], true, &flag, |_| {});
        assert!(
            result.failures.is_empty(),
            "{:?}",
            result
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert_eq!(result.moved_sources, sources);
        assert_eq!(
            fs::read(destination.0.join("tree/item")).unwrap(),
            b"move fixture"
        );
        let deleted =
            super::super::delete_worker::scan(&phone, &["delete".to_owned()], &flag, |_| {})
                .unwrap()
                .execute(&flag, |_, _| {});
        assert_eq!(deleted.completed, ["delete"]);
        assert!(fs::read_dir(&phone).unwrap().next().is_none());
        fs::remove_dir(&phone).unwrap();
    }

    #[test]
    #[ignore = "requires a writable physical MTP mount"]
    fn copies_file_and_folder_to_mtp() {
        let source = std::path::PathBuf::from(std::env::var_os("SFM_MTP_TEST_SOURCE").unwrap());
        let destination =
            std::path::PathBuf::from(std::env::var_os("SFM_MTP_TEST_DESTINATION").unwrap());
        fs::create_dir(source.join("folder")).unwrap();
        fs::write(source.join("file.txt"), b"file contents").unwrap();
        fs::write(source.join("folder/photo.txt"), b"folder contents").unwrap();
        let sources =
            ["file.txt", "folder"].map(|name| source.join(name).to_str().unwrap().to_owned());
        let result = copy(&sources, &destination, &AtomicBool::new(false), |_| {});
        assert!(
            result.failures.is_empty(),
            "{:?}",
            result
                .failures
                .iter()
                .map(|error| &error.message)
                .collect::<Vec<_>>()
        );
        assert_eq!(result.completed.len(), sources.len());
        assert_eq!(
            fs::read(destination.join("file.txt")).unwrap(),
            b"file contents"
        );
        assert_eq!(
            fs::read(destination.join("folder/photo.txt")).unwrap(),
            b"folder contents"
        );
        fs::write(source.join("file.txt"), b"replacement contents").unwrap();
        let conflict = copy(&sources[..1], &destination, &AtomicBool::new(false), |_| {});
        assert_eq!(conflict.conflicts.len(), 1);
        assert_eq!(
            fs::read(destination.join("file.txt")).unwrap(),
            b"file contents"
        );
    }

    // Invoked in a separate OS process by the crash regression below.
    #[test]
    fn transfer_reports_bytes_written_across_files() {
        use super::{transfer_with_progress, TransferProgress};
        let root = fixture("byte-progress");
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(source.join("large"), vec![42; 100_000]).unwrap();
        fs::write(source.join("small"), b"123").unwrap();
        let mut estimate = None;
        let mut writes = Vec::new();
        let result = transfer_with_progress(
            &[source.to_string_lossy().into_owned()],
            &destination,
            None,
            &[],
            false,
            &AtomicBool::new(false),
            |event| match event {
                TransferProgress::Estimate { bytes, entries } => estimate = Some((bytes, entries)),
                TransferProgress::Written(bytes) => writes.push(bytes),
                TransferProgress::Entry(_) => {}
            },
        );
        assert!(result.failures.is_empty());
        assert_eq!(estimate, Some((100_003, 3)));
        assert!(writes.len() >= 3);
        assert_eq!(writes.iter().sum::<u64>(), 100_003);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelling_one_of_two_concurrent_copies_preserves_the_other() {
        use crate::common::operation_queue::{OperationQueue, PathAccess};
        use std::sync::Barrier;

        let root = fixture("concurrent-copy");
        fs::create_dir(&root).unwrap();
        let source = root.join("file");
        fs::write(&source, b"independent copy").unwrap();
        let queue = OperationQueue::default();
        let started = Barrier::new(2);
        std::thread::scope(|scope| {
            for cancel in [true, false] {
                let destination = root.join(if cancel { "cancelled" } else { "finished" });
                fs::create_dir(&destination).unwrap();
                let permit = queue
                    .try_start_paths(vec![
                        PathAccess::entry(&source, false).unwrap(),
                        PathAccess::directory(&destination).unwrap(),
                    ])
                    .unwrap();
                let started = &started;
                let source = source.to_string_lossy().into_owned();
                scope.spawn(move || {
                    let _permit = permit;
                    let flag = AtomicBool::new(false);
                    let result = copy(&[source], &destination, &flag, |count| {
                        if count == 1 {
                            started.wait();
                            flag.store(cancel, Ordering::Release);
                        }
                    });
                    assert_eq!(result.cancelled, cancel);
                    if cancel {
                        assert!(!destination.join("file").exists());
                    } else {
                        assert_eq!(
                            fs::read(destination.join("file")).unwrap(),
                            b"independent copy"
                        );
                    }
                });
            }
        });
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scoped_copy_allows_deleting_a_destination_sibling() {
        use super::{planned_destinations, transfer_with_progress, TransferProgress};
        use crate::common::operation_queue::{OperationQueue, PathAccess};
        use std::sync::mpsc;

        let root = fixture("copy-delete-sibling");
        let source = root.join("source/test");
        let destination = root.join("share");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(destination.join("other")).unwrap();
        fs::write(source.join("file"), b"copied").unwrap();
        fs::write(destination.join("other/file"), b"removed").unwrap();
        let retained = super::create_workspace(&destination).unwrap().0;
        fs::write(retained.join("original"), b"unrelated recovery").unwrap();
        write_record(
            &retained,
            &RecoveryRecord {
                name: "unrelated".to_owned(),
                parent: identity(&destination).unwrap(),
                workspace: Some(identity(&retained).unwrap()),
                original: identity(&retained.join("original")).unwrap(),
                replacement: "unused".to_owned(),
                committed: false,
            },
        )
        .unwrap();
        let sources = vec![source.to_string_lossy().into_owned()];
        let targets = planned_destinations(&sources, &destination).unwrap();
        let queue = OperationQueue::default();
        let permit = queue
            .try_start_paths(vec![
                PathAccess::entry(&source, false).unwrap(),
                PathAccess::entry(&targets[0], true).unwrap(),
                PathAccess::transfer_directory(&destination).unwrap(),
            ])
            .unwrap();
        let (started, started_rx) = mpsc::sync_channel(1);
        let (resume, resume_rx) = mpsc::sync_channel(1);
        std::thread::scope(|scope| {
            let destination = &destination;
            let copy = scope.spawn(move || {
                let _permit = permit;
                transfer_with_progress(
                    &sources,
                    destination,
                    Some(&targets),
                    &[],
                    false,
                    &AtomicBool::new(false),
                    |event| {
                        if matches!(event, TransferProgress::Entry(1)) {
                            started.send(()).unwrap();
                            resume_rx
                                .recv_timeout(std::time::Duration::from_secs(5))
                                .unwrap();
                        }
                    },
                )
            });
            started_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            for path in [
                destination.clone(),
                destination.join("test"),
                retained.clone(),
            ] {
                assert!(queue
                    .try_start_paths(vec![PathAccess::entry(&path, true).unwrap()])
                    .is_err());
            }
            let other = destination.join("other");
            let renamed = destination.join("renamed");
            assert!(queue
                .try_start_rename(&other, &destination.join("test"))
                .is_err());
            assert!(queue
                .try_start_rename(&destination.join("test"), &renamed)
                .is_err());
            {
                let _rename = queue.try_start_rename(&other, &renamed).unwrap();
                crate::common::libfs::rename_noreplace(&other, &renamed).unwrap();
            }
            let deletion = queue
                .try_start_paths(vec![
                    PathAccess::entry(&destination.join("renamed"), true).unwrap()
                ])
                .unwrap();
            let flag = AtomicBool::new(false);
            let result = super::super::delete_worker::scan(
                destination,
                &["renamed".to_owned()],
                &flag,
                |_| {},
            )
            .unwrap()
            .execute(&flag, |_, _| {});
            assert_eq!(result.completed, ["renamed"]);
            drop(deletion);
            resume.send(()).unwrap();
            assert!(copy.join().unwrap().failures.is_empty());
        });
        assert_eq!(fs::read(destination.join("test/file")).unwrap(), b"copied");
        assert!(!destination.join("other").exists());
        assert!(!destination.join("renamed").exists());
        assert!(!destination.join("unrelated").exists());
        assert!(retained.join("original").exists());
        fs::remove_dir_all(root).unwrap();
    }

    fn recover_directory(
        parent: &std::path::Path,
        flag: &AtomicBool,
    ) -> std::io::Result<Vec<String>> {
        super::recover_directory(
            parent,
            &fs::File::open(parent)?,
            flag,
            None,
            &mut Vec::new(),
        )
    }

    #[test]
    fn crash_child() {
        let Some(root) = std::env::var_os("EFM_CRASH_ROOT") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let flag = AtomicBool::new(false);
        let action = std::env::var("EFM_CRASH_ACTION").unwrap();
        if matches!(action.as_str(), "isolate" | "recover-isolation") {
            use super::super::delete_worker;
            delete_worker::recovery::configure(&root.join("config"));
            if action == "recover-isolation" {
                let messages = delete_worker::recovery::recover().unwrap();
                fs::write(
                    root.join("recovered.json"),
                    serde_json::to_vec(&messages).unwrap(),
                )
                .unwrap();
                return;
            }
            let source = root.join("source");
            if std::env::var("EFM_CRASH_MOVE").as_deref() == Ok("true") {
                super::transfer(
                    &[source.join("tree").to_str().unwrap().to_owned()],
                    &root.join("destination"),
                    &[],
                    true,
                    &flag,
                    |_| {},
                );
            } else {
                // Simulate a legacy journal from before permanent deletion went in place.
                delete_worker::scan(&source, &["tree".into()], &flag, |_| {})
                    .unwrap()
                    .execute_checked(&flag, |_, _| {}, &|_, _, _| Ok(()));
            }
            return;
        }
        if action == "recover" {
            let messages = recover_directory(&root.join("destination"), &flag).unwrap();
            fs::write(
                root.join("recovered.json"),
                serde_json::to_vec(&messages).unwrap(),
            )
            .unwrap();
            return;
        }
        let sources = vec![root.join("source/tree").to_str().unwrap().to_owned()];
        let mut conflicts = super::transfer(
            &sources,
            &root.join("destination"),
            &[],
            false,
            &flag,
            |_| {},
        )
        .conflicts;
        assert_eq!(conflicts.len(), 1);
        for file in conflicts[0].merge.as_mut().unwrap() {
            file.replace = true;
        }
        let result = super::transfer_with_progress(
            &sources,
            &root.join("destination"),
            None,
            &conflicts,
            std::env::var("EFM_CRASH_MOVE").as_deref() == Ok("true"),
            &flag,
            |event| {
                if matches!(event, super::TransferProgress::Written(_)) {
                    super::crash_checkpoint("copy_chunk_written");
                }
            },
        );
        assert!(result.failures.is_empty());
    }

    fn crash_fixture() -> std::path::PathBuf {
        let root = fixture("process-kill");
        fs::create_dir_all(root.join("source/tree")).unwrap();
        fs::create_dir_all(root.join("destination/tree")).unwrap();
        fs::write(root.join("source/tree/a"), "new a").unwrap();
        fs::write(root.join("source/tree/b"), "new b").unwrap();
        fs::write(root.join("destination/tree/old"), "original bytes").unwrap();
        root
    }

    fn crash_process(root: &std::path::Path, stage: Option<&str>, recover: bool, moving: bool) {
        run_crash_process(
            root,
            stage,
            if recover { "recover" } else { "transfer" },
            moving,
        );
    }

    fn run_crash_process(root: &std::path::Path, stage: Option<&str>, action: &str, moving: bool) {
        use std::os::unix::process::ExitStatusExt;
        use std::process::{Command, Stdio};
        let marker = root.join("checkpoint");
        let _ = fs::remove_file(&marker);
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "workers::copy_worker::tests::crash_child",
                "--nocapture",
            ])
            .env("EFM_CRASH_ROOT", root)
            .env("EFM_CRASH_ACTION", action)
            .env("EFM_CRASH_MOVE", if moving { "true" } else { "false" })
            .env("EFM_CRASH_STAGE", stage.unwrap_or("none"))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            if stage.is_some() && marker.exists() {
                child.kill().unwrap(); // SIGKILL: no unwinding or cleanup handlers.
                let output = child.wait_with_output().unwrap();
                assert_eq!(output.status.signal(), Some(libc::SIGKILL));
                return;
            }
            if child.try_wait().unwrap().is_some() {
                let output = child.wait_with_output().unwrap();
                assert!(
                    stage.is_none() && output.status.success(),
                    "fault child exited early: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                return;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Timed out waiting for crash checkpoint {stage:?}");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn sigkill_after_isolation_recovers_nested_move_and_delete_entries() {
        for moving in [false, true] {
            for conflict in [false, true] {
                let root = fixture("isolated-recovery");
                let source = root.join("source/tree/nested");
                fs::create_dir_all(&source).unwrap();
                fs::create_dir_all(root.join("destination")).unwrap();
                let original = source.join("selected");
                fs::write(&original, b"selected contents").unwrap();
                run_crash_process(&root, Some("delete_isolated"), "isolate", moving);
                assert!(!original.exists());
                if moving {
                    assert_eq!(
                        fs::read(root.join("destination/tree/nested/selected")).unwrap(),
                        b"selected contents"
                    );
                }
                if conflict {
                    fs::write(&original, b"new occupant").unwrap();
                    run_crash_process(&root, None, "recover-isolation", moving);
                    assert_eq!(fs::read(&original).unwrap(), b"new occupant");
                    let workspace = fs::read_dir(root.join("source"))
                        .unwrap()
                        .map(|entry| entry.unwrap().path())
                        .find(|path| {
                            path.file_name()
                                .unwrap()
                                .as_encoded_bytes()
                                .starts_with(b".efm-delete-")
                        })
                        .unwrap();
                    assert_eq!(
                        fs::read(workspace.join("selected")).unwrap(),
                        b"selected contents"
                    );
                    let report = fs::read_to_string(root.join("recovered.json")).unwrap();
                    assert!(report.contains(workspace.to_str().unwrap()));
                    fs::remove_file(&original).unwrap();
                }
                run_crash_process(&root, None, "recover-isolation", moving);
                assert_eq!(fs::read(&original).unwrap(), b"selected contents");
                run_crash_process(&root, None, "recover-isolation", moving);
                assert_eq!(fs::read(root.join("recovered.json")).unwrap(), b"[]");
                fs::remove_dir_all(root).unwrap();
            }
        }
    }

    #[test]
    fn sigkill_mid_copy_keeps_original_and_allows_retry() {
        let root = CleanupPath(crash_fixture());
        let source = root.0.join("source/tree/a");
        let destination = root.0.join("destination/tree");
        let target = destination.join("a");
        let bytes = vec![0x5a; 1024 * 1024];
        fs::remove_file(root.0.join("source/tree/b")).unwrap();
        fs::write(&source, &bytes).unwrap();
        fs::write(&target, "previous").unwrap();

        crash_process(&root.0, Some("copy_chunk_written"), false, false);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        let partial = fs::read_dir(&destination)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.file_name().unwrap().to_string_lossy().starts_with(".efm-copy-"))
            .expect("interrupted temporary sibling");
        let prefix = fs::read(&partial).unwrap();
        assert!(!prefix.is_empty() && prefix.len() < bytes.len());
        assert!(bytes.starts_with(&prefix));

        crash_process(&root.0, None, true, false);
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        crash_process(&root.0, None, false, false);
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert_eq!(fs::read(destination.join("old")).unwrap(), b"original bytes");
        assert_eq!(fs::read(partial).unwrap(), prefix);
    }

    #[test]
    fn sigkill_preserves_sources_until_verified_publication() {
        for moving in [false, true] {
            for stage in [
                "file_verified",
                "destination_committed",
                "cleanup_entry_removed",
            ] {
                if !moving && stage == "cleanup_entry_removed" {
                    continue;
                }
                let root = CleanupPath(crash_fixture());
                let target = root.0.join("destination/tree");
                fs::write(target.join("a"), "previous a").unwrap();
                crash_process(&root.0, Some(stage), false, moving);
                crash_process(&root.0, None, true, false);
                assert_eq!(fs::read(target.join("old")).unwrap(), b"original bytes");
                if stage == "file_verified" {
                    assert_eq!(fs::read(target.join("a")).unwrap(), b"previous a");
                    assert!(!target.join("b").exists());
                } else {
                    assert_eq!(fs::read(target.join("a")).unwrap(), b"new a");
                    assert_eq!(fs::read(target.join("b")).unwrap(), b"new b");
                }
                if stage == "cleanup_entry_removed" {
                    assert_eq!(fs::read_dir(root.0.join("source/tree")).unwrap().count(), 1);
                } else {
                    assert_eq!(fs::read(root.0.join("source/tree/a")).unwrap(), b"new a");
                    assert_eq!(fs::read(root.0.join("source/tree/b")).unwrap(), b"new b");
                }
            }
        }
    }

    #[test]
    fn interrupted_nested_merge_requires_fresh_approval_on_retry() {
        for moving in [false, true] {
            let root = CleanupPath(fixture("merge-retry"));
            let source = root.0.join("source/tree");
            let destination = root.0.join("destination");
            let nested = destination.join("tree/nested");
            fs::create_dir_all(source.join("nested")).unwrap();
            fs::create_dir_all(&nested).unwrap();
            for name in ["a", "b"] {
                fs::write(source.join("nested").join(name), "incoming").unwrap();
                fs::write(nested.join(name), "original").unwrap();
            }
            fs::write(nested.join("only"), "destination only").unwrap();
            crash_process(&root.0, Some("file_published"), false, moving);
            crash_process(&root.0, None, true, false);

            // Directory traversal order varies. Exactly one replacement reached disk.
            let [a, b] = ["a", "b"].map(|name| nested.join(name));
            let (published, pending) = if fs::read(&a).unwrap() == b"incoming" {
                (a, b)
            } else {
                (b, a)
            };
            assert_eq!(fs::read(&published).unwrap(), b"incoming");
            assert_eq!(fs::read(&pending).unwrap(), b"original");

            let sources = [source.to_string_lossy().into_owned()];
            let flag = AtomicBool::new(false);
            let run = |choices: &[super::CopyConflict]| {
                super::transfer(&sources, &destination, choices, moving, &flag, |_| {})
            };
            let mut review = run(&[]).conflicts;
            assert_eq!(review.len(), 1);
            let choices = review[0].merge.as_mut().unwrap();
            assert_eq!(choices.len(), 2);
            for file in choices {
                file.replace = true;
            }
            fs::write(&pending, "concurrent edit").unwrap();
            let stale = run(&review);
            assert!(stale.completed.is_empty());
            assert!(stale.moved_sources.is_empty());
            assert!(stale.failures[0].message.contains("since the conflict"));
            assert_eq!(fs::read(&pending).unwrap(), b"concurrent edit");
            for name in ["a", "b"] {
                assert_eq!(
                    fs::read(source.join("nested").join(name)).unwrap(),
                    b"incoming"
                );
            }

            // The stale approval must not carry over to the fresh review.
            let mut fresh = run(&[]).conflicts;
            for file in fresh[0].merge.as_mut().unwrap() {
                assert!(!file.replace);
                file.replace = true;
            }
            let retry = run(&fresh);
            assert!(retry.failures.is_empty());
            assert_eq!(retry.completed.len(), 1);
            assert_eq!(source.exists(), !moving);
            assert_eq!(fs::read(published).unwrap(), b"incoming");
            assert_eq!(fs::read(pending).unwrap(), b"incoming");
            assert_eq!(fs::read(nested.join("only")).unwrap(), b"destination only");
        }
    }

    #[test]
    fn sigkill_recovery_is_repeatable_and_preserves_concurrent_destination() {
        for racing in [false, true] {
            let root = crash_fixture();
            // Simulate a journal left by a pre-file-staging build.
            let destination = root.join("destination");
            let stage = super::create_workspace(&destination).unwrap().0;
            fs::create_dir(stage.join("replacement")).unwrap();
            write_record(
                &stage,
                &RecoveryRecord {
                    name: "tree".into(),
                    parent: identity(&destination).unwrap(),
                    workspace: Some(identity(&stage).unwrap()),
                    original: identity(&destination.join("tree")).unwrap(),
                    replacement: identity(&stage.join("replacement")).unwrap(),
                    committed: false,
                },
            )
            .unwrap();
            fs::rename(destination.join("tree"), stage.join("original")).unwrap();
            if racing {
                fs::create_dir(root.join("destination/tree")).unwrap();
                fs::write(root.join("destination/tree/racer"), "other process").unwrap();
                crash_process(&root, None, true, false);
                assert_eq!(
                    fs::read(root.join("destination/tree/racer")).unwrap(),
                    b"other process"
                );
                let backup = fs::read_dir(root.join("destination"))
                    .unwrap()
                    .map(|e| e.unwrap().path())
                    .find(|p| p.join("original").exists())
                    .unwrap();
                assert_eq!(
                    fs::read(backup.join("original/old")).unwrap(),
                    b"original bytes"
                );
            } else {
                crash_process(&root, Some("recovery_restored"), true, false);
                crash_process(&root, None, true, false);
                assert_eq!(
                    fs::read(root.join("destination/tree/old")).unwrap(),
                    b"original bytes"
                );
            }
            assert_eq!(fs::read(root.join("source/tree/a")).unwrap(), b"new a");
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn cleanup_cancellation_or_late_changes_retain_remaining_sources_and_destination() {
        for mode in [
            "cancel",
            "source",
            "destination",
            "destination-replaced",
            "destination-child-replaced",
            "destination-replaced-after-last-file",
        ] {
            let root = fixture(mode);
            fs::create_dir_all(root.join("source/tree")).unwrap();
            fs::create_dir_all(root.join("destination")).unwrap();
            fs::write(root.join("source/tree/a"), "a").unwrap();
            fs::write(root.join("source/tree/b"), "b").unwrap();
            let flag = AtomicBool::new(false);
            let result = super::transfer(
                &[root.join("source/tree").to_str().unwrap().to_owned()],
                &root.join("destination"),
                &[],
                true,
                &flag,
                |count| {
                    if count == 5 && mode == "destination-replaced-after-last-file" {
                        let target = root.join("destination/tree");
                        fs::rename(&target, root.join("previous-tree")).unwrap();
                        fs::create_dir(&target).unwrap();
                        fs::write(target.join("a"), "a").unwrap();
                        fs::write(target.join("b"), "b").unwrap();
                    }
                    if count == 4 && mode != "destination-replaced-after-last-file" {
                        if mode == "cancel" {
                            flag.store(true, Ordering::Release);
                        } else if mode == "destination-replaced" {
                            let target = root.join("destination/tree");
                            fs::rename(&target, root.join("previous-tree")).unwrap();
                            fs::create_dir(&target).unwrap();
                            fs::write(target.join("a"), "a").unwrap();
                            fs::write(target.join("b"), "b").unwrap();
                        } else {
                            let remaining = fs::read_dir(root.join("source/tree"))
                                .unwrap()
                                .next()
                                .unwrap()
                                .unwrap()
                                .path();
                            let changed = if mode == "source" {
                                remaining
                            } else {
                                root.join("destination/tree")
                                    .join(remaining.file_name().unwrap())
                            };
                            if mode == "destination-child-replaced" {
                                let contents = fs::read(&changed).unwrap();
                                fs::rename(&changed, root.join("previous-child")).unwrap();
                                fs::write(changed, contents).unwrap();
                            } else {
                                fs::write(changed, "changed").unwrap();
                            }
                        }
                    }
                },
            );
            assert!(result.moved_sources.is_empty());
            assert_eq!(
                result.review_sources,
                vec![root.join("source/tree").to_str().unwrap().to_owned()]
            );
            assert_eq!(
                fs::read_dir(root.join("source/tree")).unwrap().count(),
                usize::from(mode != "destination-replaced-after-last-file")
            );
            assert_eq!(
                fs::read_dir(root.join("destination/tree")).unwrap().count(),
                2
            );
            if mode == "cancel" {
                assert!(result.cancelled);
            } else {
                assert_eq!(result.failures.len(), 1);
            }
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn verified_move_overwrite_removes_the_backup() {
        let root = fixture("move-overwrite");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/file"), "new").unwrap();
        fs::write(root.join("destination/file"), "old").unwrap();
        let sources = vec![root.join("source/file").to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        let conflicts = super::transfer(
            &sources,
            &root.join("destination"),
            &[],
            true,
            &flag,
            |_| {},
        )
        .conflicts;
        let result = super::transfer(
            &sources,
            &root.join("destination"),
            &conflicts,
            true,
            &flag,
            |_| {},
        );
        assert_eq!(result.moved_sources, sources);
        assert!(result.recovery.is_empty());
        assert!(!root.join("source/file").exists());
        assert_eq!(fs::read(root.join("destination/file")).unwrap(), b"new");
        assert_eq!(fs::read_dir(root.join("destination")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transfer_source_loss_and_swap_preserve_unrelated_entries_on_retry() {
        for moving in [false, true] {
            for replacement in [None, Some("stranger"), Some("original")] {
                let root = tempfile::tempdir().unwrap();
                let destination = root.path().join("destination");
                fs::create_dir(&destination).unwrap();
                let source = root.path().join("file");
                let saved = root.path().join("saved");
                let target = destination.join("file");
                fs::write(&source, "original").unwrap();
                let sources = [source.to_str().unwrap().to_owned()];
                let targets = [target.clone()];
                let flag = AtomicBool::new(false);
                let mut injected = false;
                let result = super::transfer_with_progress(
                    &sources,
                    &destination,
                    Some(&targets),
                    &[],
                    moving,
                    &flag,
                    |event| {
                        let ready = match event {
                            super::TransferProgress::Estimate { .. } => moving,
                            super::TransferProgress::Written(_) => !moving,
                            _ => false,
                        };
                        if ready && !injected {
                            fs::rename(&source, &saved).unwrap();
                            if let Some(bytes) = replacement {
                                fs::write(&source, bytes).unwrap();
                            }
                            injected = true;
                        }
                    },
                );
                assert!(injected);
                assert_eq!(result.failures.len(), 1);
                assert!(result.completed.is_empty());
                assert!(!target.exists());
                if let Some(bytes) = replacement {
                    assert_eq!(fs::read(&source).unwrap(), bytes.as_bytes());
                    fs::rename(&source, root.path().join("stranger")).unwrap();
                }
                fs::rename(&saved, &source).unwrap();
                fs::write(&target, "late arrival").unwrap();
                let retry = super::transfer(&sources, &destination, &[], moving, &flag, |_| {});
                assert_eq!(retry.conflicts.len(), 1);
                assert_eq!(fs::read(&target).unwrap(), b"late arrival");
                assert_eq!(fs::read(&source).unwrap(), b"original");
            }
        }
    }

    #[test]
    fn planned_move_renames_tree_and_sparse_file_without_copying() {
        let root = CleanupPath(fixture("rename"));
        let destination = root.0.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let tree = root.0.join("tree");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("child"), "data").unwrap();
        let sparse = root.0.join("sparse");
        let space = rustix::fs::fstatvfs(fs::File::open(&destination).unwrap()).unwrap();
        fs::File::create(&sparse)
            .unwrap()
            .set_len(space.f_bavail * space.f_frsize + 1)
            .unwrap();
        let originals = [identity(&tree).unwrap(), identity(&sparse).unwrap()];
        let sources = [tree, sparse].map(|path| path.to_str().unwrap().to_owned());
        let targets = super::planned_destinations(&sources, &destination).unwrap();
        let result = super::transfer_with_progress(
            &sources,
            &destination,
            Some(&targets),
            &[],
            true,
            &AtomicBool::new(false),
            |event| assert!(!matches!(event, super::TransferProgress::Written(_))),
        );
        assert_eq!(result.moved_sources, sources);
        assert_eq!(result.completed.len(), 2);
        assert_eq!(result.changed_destinations, targets);
        for (path, original) in targets.iter().zip(originals) {
            assert_eq!(identity(path).unwrap(), original);
        }
        assert_eq!(fs::read(destination.join("tree/child")).unwrap(), b"data");
    }

    #[test]
    fn planned_move_handles_late_collision_and_cancellation() {
        for cancel in [false, true] {
            let root = CleanupPath(fixture("rename-race"));
            let destination = root.0.join("destination");
            fs::create_dir_all(&destination).unwrap();
            let sources = ["one", "two"].map(|name| {
                let path = root.0.join(name);
                fs::write(&path, "original").unwrap();
                path.to_str().unwrap().to_owned()
            });
            let targets = super::planned_destinations(&sources, &destination).unwrap();
            let flag = AtomicBool::new(false);
            let result = super::transfer_with_progress(
                &sources,
                &destination,
                Some(&targets),
                &[],
                true,
                &flag,
                |event| {
                    if matches!(event, super::TransferProgress::Entry(1)) {
                        if cancel {
                            flag.store(true, Ordering::Release);
                        } else {
                            fs::write(&targets[1], "late").unwrap();
                        }
                    }
                },
            );
            assert_eq!(result.cancelled, cancel);
            assert_eq!(result.moved_sources, sources[..1]);
            assert_eq!(result.changed_destinations, targets[..1]);
            assert_eq!(fs::read(&sources[1]).unwrap(), b"original");
            if !cancel {
                assert_eq!(fs::read(&targets[1]).unwrap(), b"late");
                assert_eq!(result.failures.len(), 1);
            }
        }
    }

    #[test]
    fn planned_move_verifies_mixed_filesystems_before_cleanup() {
        use std::os::unix::fs::MetadataExt;
        let root = CleanupPath(fixture("mixed"));
        let destination = root.0.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let shared = std::path::Path::new("/dev/shm");
        if !shared.is_dir()
            || fs::metadata("/dev/shm").unwrap().dev() == fs::metadata(&destination).unwrap().dev()
        {
            return;
        }
        let path = shared.join(root.0.file_name().unwrap());
        fs::create_dir(&path).unwrap();
        let other = CleanupPath(path);
        let sources = [root.0.join("local"), other.0.join("other")].map(|path| {
            fs::write(&path, "original").unwrap();
            path.to_str().unwrap().to_owned()
        });
        let targets = super::planned_destinations(&sources, &destination).unwrap();
        let flag = AtomicBool::new(false);
        let result = super::transfer_with_progress(
            &sources,
            &destination,
            Some(&targets),
            &[],
            true,
            &flag,
            |event| {
                if matches!(event, super::TransferProgress::Written(_)) && targets[0].exists() {
                    flag.store(true, Ordering::Release);
                }
            },
        );
        assert!(result.cancelled);
        assert!(result.moved_sources.is_empty());
        for source in sources {
            assert_eq!(fs::read(source).unwrap(), b"original");
        }
    }

    #[test]
    fn move_checks_all_selected_sources_before_removing_any() {
        for mode in ["missing", "corrupt", "late-source", "cancel", "success"] {
            let root = CleanupPath(fixture(mode));
            let destination = root.0.join("destination");
            fs::create_dir_all(&destination).unwrap();
            let sources =
                ["first", "second"].map(|name| root.0.join(name).to_string_lossy().into_owned());
            fs::write(&sources[0], "first").unwrap();
            if mode != "missing" {
                fs::write(&sources[1], "second").unwrap();
            }
            let flag = AtomicBool::new(false);
            let result = super::transfer_with_progress(
                &sources,
                &destination,
                None,
                &[],
                true,
                &flag,
                |event| {
                    if matches!(event, super::TransferProgress::Written(_))
                        && destination.join("first").exists()
                    {
                        assert!(std::path::Path::new(&sources[0]).exists());
                        if mode == "late-source" {
                            fs::write(&sources[1], "edited").unwrap();
                        }
                        if mode == "corrupt" {
                            fs::write(destination.join("first"), "other").unwrap();
                        }
                        if mode == "cancel" {
                            flag.store(true, Ordering::Release);
                        }
                    }
                },
            );
            if mode == "success" {
                assert_eq!(result.moved_sources, sources);
                assert!(sources
                    .iter()
                    .all(|path| !std::path::Path::new(path).exists()));
            } else {
                assert!(result.moved_sources.is_empty());
                assert!(result.cancelled || !result.failures.is_empty());
                assert_eq!(fs::read(&sources[0]).unwrap(), b"first");
                if mode != "missing" {
                    let expected = if mode == "late-source" {
                        b"edited"
                    } else {
                        b"second"
                    };
                    assert_eq!(fs::read(&sources[1]).unwrap(), expected);
                }
            }
        }
    }

    #[test]
    fn conflicting_move_waits_for_the_complete_selection() {
        let root = CleanupPath(fixture("defer-move"));
        let destination = root.0.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let sources = ["first", "second"].map(|name| {
            let source = root.0.join(name);
            fs::write(&source, name).unwrap();
            source.to_string_lossy().into_owned()
        });
        fs::write(destination.join("second"), "old").unwrap();
        let flag = AtomicBool::new(false);
        let review = super::transfer(&sources, &destination, &[], true, &flag, |_| {});
        assert_eq!(review.deferred_sources, [sources[0].clone()]);
        assert_eq!(review.conflicts.len(), 1);
        assert!(!destination.join("first").exists());
        let moved = super::transfer(
            &sources,
            &destination,
            &review.conflicts,
            true,
            &flag,
            |_| {},
        );
        assert_eq!(moved.moved_sources, sources);
        assert_eq!(fs::read(destination.join("first")).unwrap(), b"first");
        assert_eq!(fs::read(destination.join("second")).unwrap(), b"second");
    }

    #[test]
    fn approved_overwrites_stage_only_one_sibling_and_preserve_late_edits() {
        let root = CleanupPath(fixture("leaf"));
        let destination = root.0.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let sources = ["first", "second"].map(|name| {
            let source = root.0.join(name);
            fs::write(&source, "incoming").unwrap();
            fs::write(destination.join(name), "old").unwrap();
            source.to_string_lossy().into_owned()
        });
        let flag = AtomicBool::new(false);
        let conflicts = copy(&sources, &destination, &flag, |_| {}).conflicts;
        let mut written = 0;
        let result = super::transfer_with_progress(
            &sources,
            &destination,
            None,
            &conflicts,
            true,
            &flag,
            |event| {
                if matches!(event, super::TransferProgress::Written(_)) {
                    let entries = fs::read_dir(&destination)
                        .unwrap()
                        .map(|e| e.unwrap().path())
                        .collect::<Vec<_>>();
                    assert_eq!(entries.len(), 3);
                    assert!(entries.iter().all(|path| path.is_file()));
                    assert_eq!(
                        entries
                            .iter()
                            .filter(|path| super::is_active_workspace(path))
                            .count(),
                        1
                    );
                    written += 1;
                    if written == 2 {
                        assert_eq!(fs::read(destination.join("first")).unwrap(), b"incoming");
                        fs::write(destination.join("second"), b"late edit").unwrap();
                    }
                }
            },
        );
        assert_eq!(written, 2);
        assert_eq!(result.failures.len(), 1);
        assert!(result.moved_sources.is_empty());
        assert_eq!(fs::read(destination.join("second")).unwrap(), b"late edit");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 2);
        for source in sources {
            assert_eq!(fs::read(source).unwrap(), b"incoming");
        }
    }

    #[test]
    fn move_verifies_tree_and_preserves_symlink_targets() {
        let root = fixture("move");
        fs::create_dir_all(root.join("source/tree")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/tree/file"), "bytes").unwrap();
        fs::write(root.join("outside"), "keep").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("source/tree/link")).unwrap();
        let source = root.join("source/tree").to_str().unwrap().to_owned();
        let result = super::transfer(
            &[source.clone()],
            &root.join("destination"),
            &[],
            true,
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(result.failures.is_empty());
        assert_eq!(result.moved_sources, vec![source]);
        assert!(!root.join("source/tree").exists());
        assert_eq!(
            fs::read(root.join("destination/tree/file")).unwrap(),
            b"bytes"
        );
        assert_eq!(fs::read(root.join("outside")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn move_cancel_change_conflict_and_same_folder_retain_sources() {
        for mode in ["cancel", "change", "conflict", "same"] {
            let root = fixture(mode);
            fs::create_dir_all(root.join("source")).unwrap();
            fs::create_dir_all(root.join("destination")).unwrap();
            let source = root.join("source/file");
            fs::write(&source, "original").unwrap();
            if mode == "conflict" {
                fs::write(root.join("destination/file"), "previous").unwrap();
            }
            let flag = AtomicBool::new(false);
            let destination = root.join(if mode == "same" {
                "source"
            } else {
                "destination"
            });
            let result = super::transfer(
                &[source.to_str().unwrap().to_owned()],
                &destination,
                &[],
                true,
                &flag,
                |_| {
                    if mode == "cancel" {
                        flag.store(true, Ordering::Release);
                    }
                    if mode == "change" {
                        fs::write(&source, "changed").unwrap();
                    }
                },
            );
            assert!(result.moved_sources.is_empty());
            assert!(source.exists());
            if mode == "cancel" {
                assert!(result.cancelled);
            }
            if mode == "conflict" {
                assert_eq!(result.conflicts.len(), 1);
                assert_eq!(
                    fs::read(root.join("destination/file")).unwrap(),
                    b"previous"
                );
            }
            if mode == "change" {
                assert_eq!(result.failures.len(), 1);
                assert_eq!(fs::read(&source).unwrap(), b"changed");
                assert_eq!(fs::read(root.join("destination/file")).unwrap(), b"changed");
            }
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn verified_copy_overwrite_removes_the_backup_and_keeps_the_source() {
        let root = fixture("overwrite");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/file"), "new bytes").unwrap();
        fs::write(root.join("destination/file"), "old bytes").unwrap();
        let sources = vec![root.join("source/file").to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        let conflict = copy(&sources, &root.join("destination"), &flag, |_| {});
        assert_eq!(conflict.conflicts.len(), 1);
        let result = copy_with_overwrites(
            &sources,
            &root.join("destination"),
            &conflict.conflicts,
            &flag,
            |_| {},
        );
        assert!(result.failures.is_empty());
        assert_eq!(result.completed.len(), 1);
        assert_eq!(fs::read(root.join("source/file")).unwrap(), b"new bytes");
        assert_eq!(
            fs::read(root.join("destination/file")).unwrap(),
            b"new bytes"
        );
        assert!(result.recovery.is_empty());
        assert_eq!(fs::read_dir(root.join("destination")).unwrap().count(), 1);
        // A later user deletion must not resurrect the backed-up destination.
        fs::remove_file(root.join("destination/file")).unwrap();
        recover_directory(&root.join("destination"), &flag).unwrap();
        assert!(!root.join("destination/file").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn releasing_destination_lock_allows_retry_even_with_an_inherited_fd() {
        let root = CleanupPath(fixture("inherited-lock"));
        fs::create_dir(&root.0).unwrap();
        let lock = super::lock_destination(&root.0).unwrap();
        let inherited = lock.0.try_clone().unwrap();
        assert!(super::lock_destination(&root.0).is_err());
        drop(lock);
        let retry = super::lock_destination(&root.0).unwrap();
        assert!(inherited.metadata().unwrap().is_dir());
        drop(retry);
    }

    fn check_folder_merge(root: &std::path::Path, destination: &std::path::Path, moving: bool) {
        let source = root.join("Merge");
        let target = destination.join("Merge");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::create_dir_all(target.join("nested")).unwrap();
        for name in ["keep", "replace"] {
            fs::write(source.join("nested").join(name), "incoming").unwrap();
            fs::write(target.join("nested").join(name), "original").unwrap();
        }
        fs::write(source.join("new"), "new").unwrap();
        fs::write(target.join("only"), "only").unwrap();
        let sources = [source.to_string_lossy().into_owned()];
        let flag = AtomicBool::new(false);
        let mut review = super::transfer(&sources, destination, &[], moving, &flag, |_| {});
        assert_eq!(review.conflicts.len(), 1);
        let files = review.conflicts[0].merge.as_mut().unwrap();
        assert_eq!(files.len(), 2);
        for item in files {
            assert!(!item.replace);
            item.replace = std::path::Path::new(&item.destination).ends_with("replace");
        }
        let merged = super::transfer(
            &sources,
            destination,
            &review.conflicts,
            moving,
            &flag,
            |_| {},
        );
        if moving {
            assert!(merged.moved_sources.is_empty());
            assert!(merged.failures[0].message.contains("skipped"));
        } else {
            assert!(
                merged.failures.is_empty(),
                "{:?}",
                merged
                    .failures
                    .iter()
                    .map(|f| &f.message)
                    .collect::<Vec<_>>()
            );
            assert_eq!(merged.completed.len(), 1);
        }
        assert_eq!(fs::read(target.join("nested/keep")).unwrap(), b"original");
        assert_eq!(
            fs::read(target.join("nested/replace")).unwrap(),
            b"incoming"
        );
        assert_eq!(fs::read(target.join("only")).unwrap(), b"only");
        assert_eq!(fs::read(target.join("new")).unwrap(), b"new");
        assert_eq!(fs::read(source.join("new")).unwrap(), b"new");
    }

    #[test]
    fn merge_respects_individual_nested_file_choices() {
        for moving in [false, true] {
            let root = CleanupPath(fixture("merge"));
            check_folder_merge(&root.0, &root.0.join("destination"), moving);
        }
    }

    #[test]
    fn directory_overwrite_replaces_matched_files_and_keeps_destination_only_entries() {
        for moving in [false, true] {
            let root = CleanupPath(crash_fixture());
            let source = root.0.join("source/tree");
            let destination = root.0.join("destination");
            let target = destination.join("tree");
            fs::create_dir(source.join("nested")).unwrap();
            fs::create_dir(target.join("nested")).unwrap();
            fs::write(source.join("nested/shared"), b"incoming").unwrap();
            fs::write(target.join("nested/shared"), b"original").unwrap();
            fs::write(target.join("nested/unique"), b"destination only").unwrap();
            let sources = [source.to_string_lossy().into_owned()];
            let flag = AtomicBool::new(false);

            let mut conflict = super::transfer(&sources, &destination, &[], moving, &flag, |_| {});
            assert!(conflict.completed.is_empty());
            assert_eq!(conflict.conflicts.len(), 1);
            assert_eq!(fs::read(source.join("nested/shared")).unwrap(), b"incoming");
            assert_eq!(fs::read(target.join("nested/shared")).unwrap(), b"original");
            assert_eq!(
                fs::read(target.join("nested/unique")).unwrap(),
                b"destination only"
            );

            let files = conflict.conflicts[0].merge.as_mut().unwrap();
            assert_eq!(files.len(), 1);
            assert!(!files[0].replace);
            files[0].replace = true;
            let overwritten = super::transfer(
                &sources,
                &destination,
                &conflict.conflicts,
                moving,
                &flag,
                |_| {},
            );
            assert!(
                overwritten.failures.is_empty(),
                "moving={moving}: {:?}",
                overwritten
                    .failures
                    .iter()
                    .map(|failure| &failure.message)
                    .collect::<Vec<_>>()
            );
            assert_eq!(overwritten.changed_destinations, [target.clone()]);
            assert!(overwritten.conflicts.is_empty());
            assert_eq!(fs::read(target.join("nested/shared")).unwrap(), b"incoming");
            assert_eq!(source.exists(), !moving);
            if !moving {
                assert_eq!(fs::read(source.join("nested/shared")).unwrap(), b"incoming");
            }
            assert_eq!(
                fs::read(target.join("nested/unique")).unwrap(),
                b"destination only"
            );

            assert!(overwritten.recovery.is_empty());
            assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
        }
    }

    #[test]
    fn directory_overwrite_rejects_nested_edits_before_approval_or_publication() {
        for edit_during_copy in [false, true] {
            let root = CleanupPath(crash_fixture());
            let source = root.0.join("source/tree");
            let destination = root.0.join("destination");
            let target = destination.join("tree");
            let nested = target.join("nested");
            fs::create_dir(&nested).unwrap();
            fs::create_dir(source.join("nested")).unwrap();
            fs::write(source.join("nested/existing.txt"), "new").unwrap();
            let changed = nested.join("existing.txt");
            fs::write(&changed, b"original").unwrap();
            let sources = [source.to_string_lossy().into_owned()];
            let flag = AtomicBool::new(false);
            let conflicts = copy(&sources, &destination, &flag, |_| {}).conflicts;
            assert_eq!(conflicts.len(), 1);
            let top_level_version = super::version(&target).unwrap();
            if !edit_during_copy {
                fs::write(&changed, b"modified by another process").unwrap();
            }

            let result = copy_with_overwrites(&sources, &destination, &conflicts, &flag, |count| {
                if edit_during_copy && count == 1 {
                    fs::write(&changed, b"modified by another process").unwrap();
                }
            });
            if !edit_during_copy {
                assert_eq!(super::version(&target).unwrap(), top_level_version);
            }
            assert!(result.completed.is_empty());
            let when = if edit_during_copy {
                "during copy"
            } else {
                "since the conflict"
            };
            assert_eq!(result.failures.len(), 1);
            assert!(
                result.failures[0].message.contains(when),
                "{}",
                result.failures[0].message
            );
            assert_eq!(fs::read(changed).unwrap(), b"modified by another process");
            assert_eq!(fs::read(source.join("a")).unwrap(), b"new a");
            assert_eq!(fs::read_dir(destination).unwrap().count(), 1);
        }
    }

    #[test]
    fn changed_conflict_requires_review_and_preserves_new_destination() {
        let root = fixture("stale");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/file"), "source").unwrap();
        fs::write(root.join("destination/file"), "old").unwrap();
        let sources = vec![root.join("source/file").to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        let conflict = copy(&sources, &root.join("destination"), &flag, |_| {});
        fs::write(root.join("destination/file"), "created by another process").unwrap();
        let result = copy_with_overwrites(
            &sources,
            &root.join("destination"),
            &conflict.conflicts,
            &flag,
            |_| {},
        );
        assert!(result.completed.is_empty());
        assert_eq!(result.failures.len(), 1);
        assert_eq!(
            fs::read(root.join("destination/file")).unwrap(),
            b"created by another process"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cancelled_overwrite_keeps_the_previous_destination_and_source() {
        let root = fixture("overwrite-cancel");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/file"), "source").unwrap();
        fs::write(root.join("destination/file"), "original").unwrap();
        let sources = vec![root.join("source/file").to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        let conflicts = copy(&sources, &root.join("destination"), &flag, |_| {}).conflicts;
        let result = copy_with_overwrites(
            &sources,
            &root.join("destination"),
            &conflicts,
            &flag,
            |_| flag.store(true, Ordering::Release),
        );
        assert!(
            result.cancelled,
            "{:?}",
            result
                .failures
                .iter()
                .map(|failure| &failure.message)
                .collect::<Vec<_>>()
        );
        assert!(result.completed.is_empty());
        assert_eq!(
            fs::read(root.join("destination/file")).unwrap(),
            b"original"
        );
        assert_eq!(fs::read(root.join("source/file")).unwrap(), b"source");
        assert_eq!(fs::read_dir(root.join("destination")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_replacement_restores_only_into_an_empty_destination() {
        for racing_destination in [false, true] {
            let root = fixture("recovery");
            fs::create_dir_all(&root).unwrap();
            let workspace = super::create_workspace(&root).unwrap().0;
            fs::write(root.join("file"), "original").unwrap();
            fs::write(workspace.join("replacement"), "replacement").unwrap();
            let record = RecoveryRecord {
                name: "file".to_owned(),
                parent: identity(&root).unwrap(),
                workspace: None,
                original: identity(&root.join("file")).unwrap(),
                replacement: identity(&workspace.join("replacement")).unwrap(),
                committed: false,
            };
            write_record(&workspace, &record).unwrap();
            fs::rename(root.join("file"), workspace.join("original")).unwrap();
            if racing_destination {
                fs::write(root.join("file"), "other process").unwrap();
            }
            let messages = recover_directory(&root, &AtomicBool::new(false)).unwrap();
            assert_eq!(messages.len(), 1);
            if racing_destination {
                assert_eq!(fs::read(root.join("file")).unwrap(), b"other process");
                assert_eq!(fs::read(workspace.join("original")).unwrap(), b"original");
            } else {
                assert_eq!(fs::read(root.join("file")).unwrap(), b"original");
                assert!(!workspace.join("original").exists());
            }
            assert_eq!(
                fs::read(workspace.join("replacement")).unwrap(),
                b"replacement"
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn recovery_preserves_original_when_parent_or_workspace_is_replaced() {
        use std::os::unix::fs::DirBuilderExt;
        for replace_parent in [true, false] {
            let root = fixture("recovery-identity");
            let parent = root.join("destination");
            fs::create_dir_all(&parent).unwrap();
            let directory = fs::File::open(&parent).unwrap();
            let workspace = super::create_workspace(&parent).unwrap().0;
            fs::write(workspace.join("original"), "keep").unwrap();
            let record = RecoveryRecord {
                name: "file".to_owned(),
                parent: identity(&parent).unwrap(),
                workspace: Some(identity(&workspace).unwrap()),
                original: identity(&workspace.join("original")).unwrap(),
                replacement: "unknown".to_owned(),
                committed: false,
            };
            write_record(&workspace, &record).unwrap();

            let retained = if replace_parent {
                let old_parent = root.join("old-destination");
                fs::rename(&parent, &old_parent).unwrap();
                fs::create_dir(&parent).unwrap();
                old_parent.join(workspace.file_name().unwrap())
            } else {
                let old_workspace = parent.join("old-workspace");
                fs::rename(&workspace, &old_workspace).unwrap();
                fs::DirBuilder::new()
                    .mode(0o700)
                    .create(&workspace)
                    .unwrap();
                fs::rename(old_workspace.join("original"), workspace.join("original")).unwrap();
                fs::rename(
                    old_workspace.join("journal.json"),
                    workspace.join("journal.json"),
                )
                .unwrap();
                workspace
            };
            let messages = super::recover_directory(
                &parent,
                &directory,
                &AtomicBool::new(false),
                None,
                &mut Vec::new(),
            )
            .unwrap();
            assert_eq!(messages.len(), 1);
            assert!(messages[0].contains("Copy recovery directory changed"));
            assert!(!parent.join("file").exists());
            assert_eq!(fs::read(retained.join("original")).unwrap(), b"keep");
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn recovery_rejects_paths_outside_the_destination_directory() {
        let root = fixture("bad-journal");
        fs::create_dir_all(&root).unwrap();
        let workspace = super::create_workspace(&root).unwrap().0;
        fs::write(workspace.join("original"), "keep").unwrap();
        let record = RecoveryRecord {
            name: "../escaped".to_owned(),
            parent: identity(&root).unwrap(),
            workspace: None,
            original: identity(&workspace.join("original")).unwrap(),
            replacement: "unknown".to_owned(),
            committed: false,
        };
        write_record(&workspace, &record).unwrap();
        let messages = recover_directory(&root, &AtomicBool::new(false)).unwrap();
        assert!(messages[0].contains("Invalid copy recovery destination"));
        assert_eq!(fs::read(workspace.join("original")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dangling_links_are_conflicts_and_same_folder_copies_preserve_link_text() {
        let root = fixture("dangling");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        std::os::unix::fs::symlink("missing-source", root.join("source/link")).unwrap();
        std::os::unix::fs::symlink("missing-destination", root.join("destination/link")).unwrap();
        let sources = vec![root.join("source/link").to_str().unwrap().to_owned()];
        let flag = AtomicBool::new(false);
        let conflict = copy(&sources, &root.join("destination"), &flag, |_| {});
        assert_eq!(conflict.conflicts.len(), 1);
        assert!(!conflict.conflicts[0].expected.is_empty());
        let duplicate = copy(&sources, &root.join("source"), &flag, |_| {});
        assert_eq!(duplicate.completed.len(), 1);
        assert_eq!(
            fs::read_link(root.join("source/link (Copy 1)")).unwrap(),
            std::path::Path::new("missing-source")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rename_conflict_validates_name_and_preserves_both_types() {
        let root = CleanupPath(fixture("rename-conflict"));
        let dest = root.0.join("destination");
        fs::create_dir_all(dest.join("item")).unwrap();
        let source = root.0.join("item");
        fs::write(&source, "incoming").unwrap();
        let sources = [source.to_string_lossy().into_owned()];
        let flag = AtomicBool::new(false);
        let mut choices = copy(&sources, &dest, &flag, |_| {}).conflicts;
        assert!(choices[0].incompatible);
        let original = dest.join("item");
        for name in ["../outside", "item", ""] {
            choices[0].rename = Some(name.into());
            assert!(choices[0].target(&original).is_err());
        }
        choices[0].rename = Some("new".into());
        let targets = [choices[0].target(&original).unwrap()];
        let result = super::transfer_with_progress(
            &sources,
            &dest,
            Some(&targets),
            &choices,
            true,
            &flag,
            |_| {},
        );
        assert_eq!(result.moved_sources, sources);
        assert!(original.is_dir());
        assert_eq!(fs::read(dest.join("new")).unwrap(), b"incoming");
    }

    #[test]
    fn oversized_replacement_stops_before_publishing_earlier_files() {
        let root = CleanupPath(fixture("replacement-space"));
        let dest = root.0.join("destination");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("second"), "old").unwrap();
        let sources =
            ["first", "second"].map(|name| root.0.join(name).to_string_lossy().into_owned());
        fs::write(&sources[0], "first").unwrap();
        let space = rustix::fs::fstatvfs(fs::File::open(&dest).unwrap()).unwrap();
        fs::File::create(&sources[1])
            .unwrap()
            .set_len(space.f_bavail * space.f_frsize + 1024 * 1024 * 1024)
            .unwrap();
        let flag = AtomicBool::new(false);
        for moving in [false, true] {
            // Copy publishes unrelated files during review. Request approval for
            // the replacement alone before testing the approved batch.
            let review_sources = if moving { &sources[..] } else { &sources[1..] };
            let review = super::transfer(review_sources, &dest, &[], moving, &flag, |_| {});
            assert_eq!(review.conflicts.len(), 1);
            let result = super::transfer(&sources, &dest, &review.conflicts, moving, &flag, |_| {});
            assert!(result.completed.is_empty());
            assert!(result.moved_sources.is_empty());
            assert!(result.failures[0].message.contains("bytes short"));
            assert!(!dest.join("first").exists());
            assert_eq!(fs::read(dest.join("second")).unwrap(), b"old");
            assert!(sources
                .iter()
                .all(|path| std::path::Path::new(path).exists()));
        }
    }

    #[test]
    fn combined_selection_must_fit_before_any_item_is_staged() {
        let root = fixture("selection-space");
        let destination = root.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let directory = fs::File::open(&destination).unwrap();
        let space = rustix::fs::fstatvfs(&directory).unwrap();
        let available = space.f_bavail * space.f_frsize;
        let size = available - available / 4;
        let sources = ["first", "second"].map(|name| {
            let path = root.join(name);
            fs::File::create(&path).unwrap().set_len(size).unwrap();
            path.to_str().unwrap().to_owned()
        });
        crate::common::devices::check_write_space(&directory, size).unwrap();
        for move_sources in [false, true] {
            let result = super::transfer(
                &sources,
                &destination,
                &[],
                move_sources,
                &AtomicBool::new(false),
                |_| panic!("Space preflight must run before transfer progress"),
            );
            assert!(result.completed.is_empty());
            assert_eq!(result.failures.len(), 1);
            assert!(result.failures[0].message.contains("bytes short"));
            assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
            for source in &sources {
                assert_eq!(fs::metadata(source).unwrap().len(), size);
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn copy_and_move_reject_insufficient_space_before_staging() {
        let root = fixture("insufficient-space");
        let destination = root.join("destination");
        fs::create_dir_all(&destination).unwrap();
        let source = root.join("sparse");
        let directory = fs::File::open(&destination).unwrap();
        let space = rustix::fs::fstatvfs(&directory).unwrap();
        let required = space.f_bavail * space.f_frsize + 1024 * 1024 * 1024;
        fs::File::create(&source)
            .unwrap()
            .set_len(required)
            .unwrap();
        let sources = [source.to_str().unwrap().to_owned()];

        for move_sources in [false, true] {
            let result = super::transfer(
                &sources,
                &destination,
                &[],
                move_sources,
                &AtomicBool::new(false),
                |_| {},
            );
            assert!(result.completed.is_empty());
            assert_eq!(result.failures.len(), 1);
            assert!(result.failures[0]
                .message
                .contains("Not enough space on the destination"));
            assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
            assert_eq!(fs::metadata(&source).unwrap().len(), required);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn copies_verified_tree_without_following_links() {
        let root = fixture("tree");
        fs::create_dir_all(root.join("source/nested")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("source/nested/file"), "bytes").unwrap();
        fs::write(root.join("outside/keep"), "keep").unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("source/link")).unwrap();
        for (path, nanos) in [
            ("source", 123_456_789),
            ("source/nested", 234_567_891),
            ("source/nested/file", 345_678_912),
        ] {
            let modified = UNIX_EPOCH + std::time::Duration::new(1_600_000_000, nanos);
            fs::File::open(root.join(path))
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(modified))
                .unwrap();
        }
        use rustix::fs::{getxattr, setxattr, XattrFlags};
        use std::os::unix::fs::PermissionsExt;
        let attribute = "user.efm-test";
        let value = b"metadata\0with binary bytes";
        let mut attributed = Vec::new();
        for path in ["source/nested", "source/nested/file"] {
            match setxattr(root.join(path), attribute, value, XattrFlags::empty()) {
                Ok(()) => attributed.push(path),
                Err(rustix::io::Errno::NOTSUP) => {}
                Err(error) => panic!("Could not set fixture xattr: {error}"),
            }
        }
        fs::set_permissions(
            root.join("source/nested"),
            fs::Permissions::from_mode(0o550),
        )
        .unwrap();
        fs::set_permissions(
            root.join("source/nested/file"),
            fs::Permissions::from_mode(0o440),
        )
        .unwrap();
        let source = root.join("source").to_string_lossy().into_owned();
        let result = copy(
            &[source],
            &root.join("destination"),
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(result.completed.len(), 1);
        assert!(result.failures.is_empty());
        assert_eq!(
            fs::read(root.join("destination/source/nested/file")).unwrap(),
            b"bytes"
        );
        assert_eq!(
            fs::read_link(root.join("destination/source/link")).unwrap(),
            root.join("outside")
        );
        assert_eq!(fs::read(root.join("outside/keep")).unwrap(), b"keep");
        for path in ["source", "source/nested", "source/nested/file"] {
            let modified = |path| fs::metadata(path).unwrap().modified().unwrap();
            assert_eq!(
                modified(root.join("destination").join(path)),
                modified(root.join(path)),
                "{path}"
            );
        }
        let copied_tree = root.join("destination/source/nested");
        assert_eq!(
            fs::metadata(&copied_tree).unwrap().permissions().mode() & 0o777,
            0o550
        );
        for path in attributed {
            let mut bytes = [0; 64];
            let length = getxattr(
                root.join("destination").join(path),
                attribute,
                &mut bytes[..],
            )
            .unwrap();
            assert_eq!(&bytes[..length], value);
        }
        for directory in [root.join("source/nested"), copied_tree] {
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concurrent_destination_blocks_folder_creation() {
        use std::os::unix::fs::PermissionsExt;

        let root = fixture("readonly-conflict");
        let source = root.join("source");
        let nested = source.join("nested");
        let destination = root.join("destination");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(nested.join("file"), b"source").unwrap();
        fs::set_permissions(&nested, fs::Permissions::from_mode(0o500)).unwrap();
        let target = destination.join("source");
        let result = copy(
            &[source.to_str().unwrap().to_owned()],
            &destination,
            &AtomicBool::new(false),
            |count| {
                if count == 1 {
                    fs::write(&target, b"concurrent destination").unwrap();
                }
            },
        );
        assert_eq!(result.conflicts.len(), 1);
        assert!(result.recovery.is_empty());
        assert_eq!(fs::read(target).unwrap(), b"concurrent destination");
        assert_eq!(fs::read_dir(destination).unwrap().count(), 1);
        assert_eq!(fs::read(nested.join("file")).unwrap(), b"source");
        fs::set_permissions(nested, fs::Permissions::from_mode(0o700)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn same_folder_copy_uses_copy_name_and_conflicts_preserve_both_entries() {
        let root = fixture("conflict");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/report.txt"), "original").unwrap();
        fs::write(root.join("destination/report.txt"), "existing").unwrap();
        let source = root
            .join("source/report.txt")
            .to_string_lossy()
            .into_owned();
        let conflict = copy(
            &[source],
            &root.join("destination"),
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(conflict.conflicts.len(), 1);
        assert_eq!(
            fs::read(root.join("destination/report.txt")).unwrap(),
            b"existing"
        );
        let local = root
            .join("source/report.txt")
            .to_string_lossy()
            .into_owned();
        let duplicate = copy(
            &[local],
            &root.join("source"),
            &AtomicBool::new(false),
            |_| {},
        );
        assert_eq!(duplicate.completed.len(), 1);
        assert_eq!(
            fs::read(root.join("source/report (Copy 1).txt")).unwrap(),
            b"original"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn active_copy_rejects_replaced_parent_or_temporary_file() {
        for replace_parent in [true, false] {
            let root = fixture("copy-replaced-directory");
            let destination = root.join("destination");
            fs::create_dir_all(&destination).unwrap();
            let source = root.join("source");
            fs::write(&source, b"source bytes").unwrap();
            let retained = root.join("retained");
            let mut replacement = None;
            let result = super::transfer_with_progress(
                &[source.to_string_lossy().into_owned()],
                &destination,
                None,
                &[],
                false,
                &AtomicBool::new(false),
                |progress| {
                    if matches!(progress, super::TransferProgress::Written(_))
                        && replacement.is_none()
                    {
                        let workspace = fs::read_dir(&destination)
                            .unwrap()
                            .next()
                            .unwrap()
                            .unwrap()
                            .path();
                        let path = if replace_parent {
                            &destination
                        } else {
                            &workspace
                        };
                        fs::rename(path, &retained).unwrap();
                        fs::create_dir(path).unwrap();
                        fs::write(path.join("sentinel"), b"unrelated").unwrap();
                        replacement = Some(path.clone());
                    }
                },
            );
            assert!(result.completed.is_empty());
            assert_eq!(result.failures.len(), 1);
            assert!(!destination.join("source").exists());
            assert_eq!(
                fs::read(replacement.unwrap().join("sentinel")).unwrap(),
                b"unrelated"
            );
            if replace_parent {
                assert_eq!(fs::read_dir(&retained).unwrap().count(), 0);
            } else {
                assert_eq!(fs::read(&retained).unwrap(), b"source bytes");
            }
            assert_eq!(fs::read(source).unwrap(), b"source bytes");
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn cancellation_removes_staging_and_preserves_source() {
        let root = fixture("cancel");
        fs::create_dir_all(root.join("source")).unwrap();
        fs::create_dir_all(root.join("destination")).unwrap();
        fs::write(root.join("source/first"), "first").unwrap();
        fs::write(root.join("source/second"), "second").unwrap();
        let flag = AtomicBool::new(false);
        let source = root.join("source").to_string_lossy().into_owned();
        let result = copy(&[source], &root.join("destination"), &flag, |_| {
            flag.store(true, Ordering::Release)
        });
        assert!(result.cancelled);
        assert_eq!(fs::read(root.join("source/first")).unwrap(), b"first");
        assert!(!root.join("destination/source").exists());
        assert!(fs::read_dir(root.join("destination"))
            .unwrap()
            .next()
            .is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
