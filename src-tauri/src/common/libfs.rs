use super::file_metadata::{get_content_type, perms_from_stats};
use super::filesystem::{FilesystemCapabilities, FsError};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Serialize;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

/**
 * Represents a file or directory entry with its metadata.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub path: String,
    pub href: String,
    pub location: String,
    pub content_type: String,
    #[cfg(target_os = "linux")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_icon: Option<&'static str>,
    pub size: u64,
    pub mtime: i64,
    pub atime: i64,
    pub ctime: i64,
    pub created: Option<i64>,
    pub is_directory: bool,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub is_lossy: bool,
    pub is_readable: bool,
    pub is_symlink: bool,
    pub is_writable: bool,
    #[cfg(unix)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unix_permissions: Option<UnixPermissions>,
}

#[cfg(unix)]
#[derive(Serialize)]
pub struct UnixPermissions {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

/**
 * Represents a failure encountered while listing a directory.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingFailure {
    pub path: String,
    pub message: String,
}

/**
 * Represents the result of listing a directory, including its entries and any failures.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryListing {
    pub entries: Vec<FileEntry>,
    pub failures: Vec<ListingFailure>,
    pub capabilities: FilesystemCapabilities,
}

#[derive(serde::Serialize, Default)]
pub struct ProgressiveListing {
    pub entries: Vec<FileEntry>,
    pub failures: Vec<ListingFailure>,
    pub deferred: Vec<DeferredEntry>,
}

#[derive(Serialize)]
pub struct DeferredEntry {
    pub uri: String,
    pub path: String,
}

/// Converts an existing regular-file path to an encoded URI for GIO.
#[cfg(target_os = "linux")]
pub fn entry_uri(path: &Path) -> Result<String, String> {
    use gio::prelude::FileExt;
    if !path.is_absolute() {
        return Err("Expected an absolute local path".to_owned());
    }
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("Only regular files can be opened with an application".to_owned());
    }
    Ok(gio::File::for_path(path).uri().to_string())
}

#[cfg(target_os = "linux")]
pub fn is_native_program(path: &Path) -> bool {
    use gio::prelude::*;
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    // AppImage MIME types can be inferred from the filename alone.
    let mut magic = [0; 4];
    if fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_err()
        || &magic != b"\x7fELF"
    {
        return false;
    }
    gio::File::for_path(path)
        .query_info(
            "standard::content-type",
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .is_ok_and(|info| {
            matches!(
                info.content_type().as_deref(),
                Some(
                    "application/x-executable"
                        | "application/x-pie-executable"
                        | "application/vnd.appimage"
                        | "application/x-iso9660-appimage"
                )
            )
        })
}

/**
 * Retrieves the metadata for a file or directory, following symlinks if necessary.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 *
 * # Returns
 * * A tuple containing the metadata and a boolean indicating if the path is a symlink.
 */

fn entry_metadata(path: &Path) -> io::Result<(Metadata, bool)> {
    let link_metadata = fs::symlink_metadata(path)?;
    let is_symlink = link_metadata.file_type().is_symlink();
    let metadata = if is_symlink {
        fs::metadata(path).unwrap_or(link_metadata)
    } else {
        link_metadata
    };

    Ok((metadata, is_symlink))
}

/**
 * Converts a `SystemTime` to a Unix timestamp in seconds.
 *
 * # Arguments
 * * `time` - The `SystemTime` to convert.
 *
 * # Returns
 * * The Unix timestamp as an `i64`.
 */
fn timestamp(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => {
            let duration = error.duration();
            let seconds = -(duration.as_secs() as i128) - i128::from(duration.subsec_nanos() != 0);
            seconds.max(i64::MIN as i128) as i64
        }
    }
}

/**
 * Retrieves the changed time (ctime) for the given metadata.
 *
 * # Arguments
 * * `metadata` - The metadata of the file or directory.
 *
 * # Returns
 * * The changed time as a Unix timestamp in seconds.
 */
fn changed_time(metadata: &Metadata) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.ctime()
    }
    #[cfg(windows)]
    {
        metadata
            .created()
            .map(timestamp)
            .unwrap_or_else(|_| timestamp(UNIX_EPOCH))
    }
}

/**
 * Retrieves the file entry for the given path, including its metadata and attributes.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 *
 * # Returns
 * * An `io::Result` containing the `FileEntry` if successful.
 */
pub fn get_file(path: &Path) -> io::Result<FileEntry> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;

    let (metadata, is_symlink) = entry_metadata(path)?;
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let path_string = path.to_string_lossy().into_owned();
    let is_directory = metadata.is_dir();
    let (is_readable, is_writable) = perms_from_stats(path, &metadata);
    let mtime = metadata
        .modified()
        .map(timestamp)
        .unwrap_or_else(|_| timestamp(UNIX_EPOCH));
    let atime = metadata
        .accessed()
        .map(timestamp)
        .unwrap_or_else(|_| timestamp(UNIX_EPOCH));

    Ok(FileEntry {
        id: STANDARD.encode(path_string.as_bytes()),
        display_name: name.clone(),
        content_type: get_content_type(&name, is_directory),
        #[cfg(target_os = "linux")]
        folder_icon: is_directory
            .then(|| super::icon_manager::folder_icon_name(path))
            .flatten(),
        is_hidden: name.starts_with('.'),
        is_lossy: path.to_str().is_none(),
        is_dir: is_directory,
        is_directory,
        created: metadata.created().ok().map(timestamp),
        is_symlink,
        is_readable,
        is_writable,
        #[cfg(unix)]
        unix_permissions: Some(UnixPermissions {
            mode: metadata.mode() & 0o7777,
            uid: metadata.uid(),
            gid: metadata.gid(),
        }),
        size: metadata.len(),
        mtime,
        atime,
        ctime: changed_time(&metadata),
        path: path_string.clone(),
        href: path_string,
        location: path.parent().unwrap_or(path).to_string_lossy().into_owned(),
        name,
    })
}

/**
 * Creates a new directory with a unique name under the specified parent directory.
 *
 * # Arguments
 * * `parent` - The path to the parent directory.
 *
 * # Returns
 * * An `io::Result` containing the path to the newly created directory if successful.
 */
pub fn mkdir(parent: &Path) -> io::Result<PathBuf> {
    for index in 0..100_000 {
        let name = if index == 0 {
            "New Folder".to_owned()
        } else {
            format!("New Folder ({index})")
        };
        let destination = parent.join(name);
        match fs::create_dir(&destination) {
            Ok(()) => return Ok(destination),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available folder name",
    ))
}

/**
 * Renames a file or directory to a new location without replacing an existing file.
 *
 * # Arguments
 * * `source` - The path to the source file or directory.
 * * `destination` - The path to the destination file or directory.
 *
 * # Returns
 * * An `io::Result` indicating success or failure.
 */
#[cfg(target_os = "linux")]
pub fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let source = CString::new(source.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid source path"))?;
    let destination = CString::new(destination.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Invalid destination path"))?;
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/**
 * Records the result of inspecting a file or directory entry.
 *
 * # Arguments
 * * `entries` - A mutable reference to the vector of successful entries.
 * * `failures` - A mutable reference to the vector of listing failures.
 * * `path` - The path of the entry being inspected.
 * * `result` - The result of the inspection.
 */
#[cfg(windows)]
pub fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;

    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let result = unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) };
    if result != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/**
 * Provides a fallback implementation of `rename_noreplace` for unsupported platforms.
 *
 * # Arguments
 * * `_source` - The path to the source file or directory.
 * * `_destination` - The path to the destination file or directory.
 *
 * # Returns
 * * An `io::Result` indicating that the operation is unsupported.
 */
#[cfg(not(any(target_os = "linux", windows)))]
pub fn rename_noreplace(_source: &Path, _destination: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Safe rename is not supported on this platform",
    ))
}

/**
 * Records the result of inspecting multiple file or directory entries.
 *
 * # Arguments
 * * `paths` - A slice of paths to inspect.
 * * `inspect` - A function that inspects a path and returns a result.
 *
 * # Returns
 * * A vector of `io::Result` containing the inspection results for each path.
 */
fn record_entry_result<T>(
    entries: &mut Vec<T>,
    failures: &mut Vec<ListingFailure>,
    path: String,
    result: io::Result<T>,
) {
    match result {
        Ok(entry) => entries.push(entry),
        Err(error) => failures.push(ListingFailure {
            path,
            message: error.to_string(),
        }),
    }
}

/**
 * Inspects multiple file or directory entries concurrently.
 *
 * # Arguments
 * * `paths` - A slice of paths to inspect.
 * * `inspect` - A function that inspects a path and returns a result.
 *
 * # Returns
 * * A vector of `io::Result` containing the inspection results for each path.
 */
fn inspect_entries<T: Send>(
    paths: &[PathBuf],
    inspect: impl Fn(&Path) -> io::Result<T> + Sync,
) -> Vec<io::Result<T>> {
    const CONCURRENCY: usize = 32;
    let next_index = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    let mut results: Vec<_> = std::iter::repeat_with(|| None).take(paths.len()).collect();

    thread::scope(|scope| {
        for _ in 0..paths.len().min(CONCURRENCY) {
            let sender = sender.clone();
            let inspect = &inspect;
            let next_index = &next_index;
            scope.spawn(move || loop {
                let index = next_index.fetch_add(1, Ordering::Relaxed);
                let Some(path) = paths.get(index) else { break };
                if sender.send((index, inspect(path))).is_err() {
                    break;
                }
            });
        }
        drop(sender);
        for (index, result) in receiver {
            results[index] = Some(result);
        }
    });

    results
        .into_iter()
        .map(|result| result.expect("entry inspection completed"))
        .collect()
}

/**
 * Lists the contents of a directory, including files and subdirectories.
 *
 * # Arguments
 * * `path` - The path to the directory to list.
 *
 * # Returns
 * * A `Result` containing a `DirectoryListing` if successful, or an error message if failed.
 */
pub fn list_directory(path: &str) -> Result<DirectoryListing, FsError> {
    let entries = fs::read_dir(path).map_err(|error| FsError::io("list folder", path, error))?;
    let mut files = Vec::new();
    let mut failures = Vec::new();
    let mut paths = Vec::new();
    let mut items = Vec::new();

    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                #[cfg(windows)]
                if is_protected_directory_link(&entry) {
                    continue;
                }
                #[cfg(target_os = "linux")]
                if crate::workers::copy_worker::is_active_workspace(&path) {
                    continue;
                }
                items.push(Ok(paths.len()));
                paths.push(path);
            }
            Err(error) => items.push(Err(error)),
        }
    }

    let results = inspect_entries(&paths, |entry_path| {
        get_file(entry_path)
            .map(|mut file| {
                file.location = path.to_owned();
                file
            })
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("Could not inspect {}: {error}", entry_path.display()),
                )
            })
    });
    let mut results = results.into_iter();
    for item in items {
        match item {
            Ok(index) => record_entry_result(
                &mut files,
                &mut failures,
                paths[index].to_string_lossy().into_owned(),
                results.next().expect("entry inspection result"),
            ),
            Err(error) => {
                record_entry_result(&mut files, &mut failures, path.to_owned(), Err(error))
            }
        }
    }

    files.sort_by(|left, right| {
        right
            .is_directory
            .cmp(&left.is_directory)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(DirectoryListing {
        entries: files,
        failures,
        capabilities: FilesystemCapabilities::for_local_path(Path::new(path)),
    })
}

/// Reads a directory through GIO when the provider has no local filesystem path.
#[cfg(target_os = "linux")]
pub fn list_provider_directory(file: &gio::File) -> Result<DirectoryListing, FsError> {
    with_provider_timeout(|cancellable| enumerate_provider_directory(file, cancellable))
}

#[cfg(target_os = "linux")]
pub(crate) fn with_provider_timeout<T>(operation: impl FnOnce(&gio::Cancellable) -> T) -> T {
    let cancellable = gio::Cancellable::new();
    with_provider_deadline(&cancellable, || operation(&cancellable))
}

#[cfg(target_os = "linux")]
pub(crate) fn with_provider_deadline<T>(
    cancellable: &gio::Cancellable,
    operation: impl FnOnce() -> T,
) -> T {
    use gio::prelude::*;

    let (finished, deadline) = mpsc::channel::<()>();
    thread::scope(|scope| {
        let cancel = cancellable.clone();
        scope.spawn(move || {
            if deadline.recv_timeout(std::time::Duration::from_secs(20))
                == Err(mpsc::RecvTimeoutError::Timeout)
            {
                cancel.cancel();
            }
        });
        let result = operation();
        drop(finished);
        result
    })
}

#[cfg(target_os = "linux")]
fn enumerate_provider_directory(
    file: &gio::File,
    cancellable: &gio::Cancellable,
) -> Result<DirectoryListing, FsError> {
    use gio::prelude::*;

    let location = file.uri().to_string();
    let provider_error = |error| FsError::provider("list folder", &location, error, cancellable.is_cancelled());
    let enumerator = file
        .enumerate_children(
            PROVIDER_ATTRIBUTES,
            gio::FileQueryInfoFlags::NONE,
            Some(cancellable),
        )
        .map_err(provider_error)?;
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    loop {
        let info = match enumerator.next_file(Some(cancellable)) {
            Ok(Some(info)) => info,
            Ok(None) => break,
            Err(error) if entries.is_empty() => return Err(provider_error(error)),
            Err(error) => {
                failures.push(ListingFailure {
                    path: location.clone(),
                    message: provider_error(error).message,
                });
                break;
            }
        };
        match provider_entry(&enumerator, &info, &location) {
            Ok(entry) => entries.push(entry),
            Err(message) => failures.push(ListingFailure {
                path: location.clone(),
                message,
            }),
        }
    }
    Ok(DirectoryListing { entries, failures, capabilities: FilesystemCapabilities::URI_ONLY })
}

#[cfg(target_os = "linux")]
pub(crate) const PROVIDER_ATTRIBUTES: &str =
    "standard::name,standard::display-name,standard::type,standard::is-hidden,\
                      standard::is-symlink,standard::size,standard::content-type,\
                      time::modified,time::access,time::changed,access::can-read";

#[cfg(target_os = "linux")]
pub(crate) fn provider_entry(
    enumerator: &gio::FileEnumerator,
    info: &gio::FileInfo,
    location: &str,
) -> Result<FileEntry, String> {
    use gio::prelude::*;

    if !info.has_attribute("standard::name") {
        return Err("Network provider returned an unnamed entry".to_owned());
    }
    let name = info.name();
    if name.file_name() != Some(name.as_os_str()) {
        return Err("Network provider returned an invalid entry name".to_owned());
    }
    let path = enumerator.child(info).uri().to_string();
    crate::parse_network_location(&path)?;
    Ok(provider_metadata(info, location, path))
}

#[cfg(target_os = "linux")]
fn provider_metadata(info: &gio::FileInfo, location: &str, path: String) -> FileEntry {
    let name = info.name();
    let name = name.to_string_lossy().into_owned();
    let is_hidden = name.starts_with('.') || info.boolean("standard::is-hidden");
    let display_name = info
        .attribute_string("standard::display-name")
        .map_or_else(|| name.clone(), |value| value.to_string());
    let is_directory =
        info.has_attribute("standard::type") && info.file_type() == gio::FileType::Directory;
    let timestamp = |attribute| {
        info.attribute_uint64(attribute)
            .try_into()
            .unwrap_or(i64::MAX)
    };
    FileEntry {
        id: STANDARD.encode(&path),
        name,
        display_name,
        href: path.clone(),
        path,
        location: location.to_owned(),
        content_type: info
            .attribute_string("standard::content-type")
            .map(|value| value.to_string())
            .unwrap_or_default(),
        folder_icon: None,
        size: info.attribute_uint64("standard::size"),
        mtime: timestamp("time::modified"),
        atime: timestamp("time::access"),
        ctime: timestamp("time::changed"),
        created: None,
        is_directory,
        is_dir: is_directory,
        is_hidden,
        is_lossy: false,
        is_readable: !info.has_attribute("access::can-read") || info.boolean("access::can-read"),
        is_symlink: info.boolean("standard::is-symlink"),
        is_writable: false,
        unix_permissions: None,
    }
}

/// Completes a local path prefix with matching directories.
pub fn complete_directories(input: &str) -> io::Result<Vec<String>> {
    let path = Path::new(input);
    let trailing_separator =
        input.ends_with(std::path::MAIN_SEPARATOR) || (cfg!(windows) && input.ends_with('/'));
    let (directory, prefix) = if trailing_separator {
        (path, "")
    } else {
        let Some(parent) = path.parent() else {
            return Ok(Vec::new());
        };
        (
            parent,
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(""),
        )
    };
    let mut matches = Vec::new();
    for entry in fs::read_dir(directory)?.take(4096).flatten() {
        #[cfg(windows)]
        if is_protected_directory_link(&entry) {
            continue;
        }
        #[cfg(target_os = "linux")]
        if crate::workers::copy_worker::is_active_workspace(&entry.path()) {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.starts_with(prefix) || (name.starts_with('.') && !prefix.starts_with('.')) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || (kind.is_symlink() && entry.path().is_dir()) {
            if let Ok(mut path) = entry.path().into_os_string().into_string() {
                path.push(std::path::MAIN_SEPARATOR);
                matches.push(path);
            }
        }
    }
    matches.sort_unstable();
    matches.truncate(20);
    Ok(matches)
}

#[derive(Serialize)]
pub struct FolderContents {
    files: usize,
    folders: usize,
}

pub fn folder_contents(path: &Path) -> io::Result<FolderContents> {
    let mut contents = FolderContents {
        files: 0,
        folders: 0,
    };
    for entry in fs::read_dir(path)? {
        if contents.files + contents.folders >= 100_000 {
            return Err(io::Error::other(
                "Folder exceeds the 100,000-entry scan limit",
            ));
        }
        if entry?.file_type()?.is_dir() {
            contents.folders += 1;
        } else {
            contents.files += 1;
        }
    }
    Ok(contents)
}

#[cfg(unix)]
pub fn set_entry_executable(path: &Path, executable: bool) -> io::Result<FileEntry> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    let mode = metadata.permissions().mode();
    let mode = if executable {
        mode | 0o111
    } else {
        mode & !0o111
    };
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    get_file(path)
}

/// Sums logical file sizes without following links or opening file contents.
pub fn folder_size(path: &Path, cancelled: &std::sync::atomic::AtomicBool) -> io::Result<u64> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    const MAX_ENTRIES: usize = 100_000;
    const MAX_DEPTH: usize = 128;

    if cancelled.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Folder size calculation cancelled",
        ));
    }
    let root = fs::symlink_metadata(path)?;
    if !root.is_dir() || is_link_or_reparse_point(&root) {
        return Err(io::Error::other(
            "Expected a folder without a symbolic link",
        ));
    }

    let mut directories = vec![fs::read_dir(path)?];
    let mut visited = 0;
    let mut bytes = 0u64;
    while let Some(directory) = directories.last_mut() {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Folder size calculation cancelled",
            ));
        }
        let Some(entry) = directory.next() else {
            directories.pop();
            continue;
        };
        let entry = entry?;
        visited += 1;
        if visited > MAX_ENTRIES {
            return Err(io::Error::other(
                "Folder exceeds the 100,000-entry scan limit",
            ));
        }
        let metadata = entry.metadata()?;
        if is_link_or_reparse_point(&metadata) {
            continue;
        }
        #[cfg(unix)]
        if metadata.dev() != root.dev() {
            continue;
        }
        if metadata.is_dir() {
            if directories.len() >= MAX_DEPTH {
                return Err(io::Error::other("Folder exceeds the scan depth limit"));
            }
            directories.push(fs::read_dir(entry.path())?);
        } else if metadata.is_file() {
            bytes = bytes
                .checked_add(metadata.len())
                .ok_or_else(|| io::Error::other("Folder size is too large to report"))?;
        }
    }
    Ok(bytes)
}

#[cfg(windows)]
fn is_protected_directory_link(entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;

    entry
        .metadata()
        .is_ok_and(|metadata| protected_directory_link_attributes(metadata.file_attributes()))
}

#[cfg(windows)]
pub(super) fn protected_directory_link_attributes(attributes: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM,
    };

    // Windows uses hidden system junctions for compatibility with old profile paths.
    const PROTECTED_LINK: u32 = FILE_ATTRIBUTE_DIRECTORY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_SYSTEM;
    attributes & PROTECTED_LINK == PROTECTED_LINK
}

fn is_link_or_reparse_point(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn protected_directory_links_require_all_four_windows_attributes() {
        use super::protected_directory_link_attributes;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_SYSTEM,
        };

        let flags = [
            FILE_ATTRIBUTE_DIRECTORY,
            FILE_ATTRIBUTE_HIDDEN,
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_SYSTEM,
        ];
        let protected = flags.iter().fold(0, |mask, flag| mask | flag);
        assert!(protected_directory_link_attributes(protected));
        for flag in flags {
            assert!(!protected_directory_link_attributes(protected & !flag));
        }
    }

    #[cfg(unix)]
    use super::perms_from_stats;
    use super::{
        entry_metadata, get_content_type, get_file, inspect_entries, list_directory, mkdir,
        record_entry_result, rename_noreplace, timestamp,
    };
    use std::fs;
    use std::io;
    use std::path::Path;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[cfg(unix)]
    fn create_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn create_symlink(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_dir(target, link)
    }

    #[cfg(unix)]
    #[test]
    fn properties_count_direct_entries_and_toggle_only_regular_files() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfm-properties-{nonce}"));
        let folder = root.join("folder");
        fs::create_dir_all(&folder).unwrap();
        let file = root.join("program");
        fs::write(&file, b"contents").unwrap();
        fs::write(folder.join("nested"), b"contents").unwrap();
        let link = root.join("link");
        symlink(&file, &link).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let contents = super::folder_contents(&root).unwrap();
        assert_eq!((contents.folders, contents.files), (1, 2));
        assert!(super::set_entry_executable(&link, true).is_err());
        assert!(super::set_entry_executable(&folder, true).is_err());
        let mode = |executable| {
            super::set_entry_executable(&file, executable)
                .unwrap()
                .unix_permissions
                .unwrap()
                .mode
        };
        assert_eq!(mode(true), 0o751);
        assert_eq!(mode(false), 0o640);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn folder_size_counts_nested_files_and_skips_symlinks() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfm-folder-size-{nonce}"));
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("file"), b"abc").unwrap();
        fs::write(root.join("nested/.hidden"), b"12345").unwrap();
        create_symlink(&root, &root.join("nested/cycle")).unwrap();
        create_symlink(&root.join("file"), &root.join("file-link")).unwrap();
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(super::folder_size(&root, &cancelled).unwrap(), 8);
        assert!(super::folder_size(&root.join("nested/cycle"), &cancelled).is_err());
        cancelled.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(
            super::folder_size(&root, &cancelled).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn completion_returns_only_matching_directories_with_a_trailing_separator() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfm-location-completion-{nonce}"));
        fs::create_dir_all(root.join("Folder A")).unwrap();
        fs::create_dir(root.join(".Folder hidden")).unwrap();
        fs::write(root.join("Folder file"), b"").unwrap();
        let prefix = root.join("Fo");
        let matches = super::complete_directories(prefix.to_str().unwrap()).unwrap();
        let mut expected = root
            .join("Folder A")
            .into_os_string()
            .into_string()
            .unwrap();
        expected.push(std::path::MAIN_SEPARATOR);
        assert_eq!(matches, vec![expected]);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn open_uri_encodes_literal_paths_and_rejects_non_files() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-open-uri-{nonce}"));
        fs::create_dir(&root).unwrap();
        let path = root.join("quote ' # percent% ; dollar$.txt");
        fs::write(&path, "fixture").unwrap();
        let uri = super::entry_uri(&path).unwrap();
        assert!(uri.starts_with("file:///"));
        assert!(uri.contains("%20") && uri.contains("%23") && uri.contains("%25"));
        assert!(!uri.contains(' '));
        assert!(super::entry_uri(&root).is_err());
        assert!(super::entry_uri(&root.join("missing")).is_err());
        assert!(super::entry_uri(std::path::Path::new("relative.txt")).is_err());
        std::os::unix::fs::symlink(&path, root.join("link")).unwrap();
        assert!(super::entry_uri(&root.join("link")).is_ok());
        std::os::unix::fs::symlink(root.join("missing"), root.join("broken")).unwrap();
        assert!(super::entry_uri(&root.join("broken")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_program_detection_requires_binary_contents() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("sfm-native-program-{nonce}"));
        fs::create_dir(&root).unwrap();
        let binary = root.join("Native ' program");
        fs::copy(std::env::current_exe().unwrap(), &binary).unwrap();
        assert!(super::is_native_program(&binary));
        let appimage = root.join("Native ' program.AppImage");
        fs::rename(binary, &appimage).unwrap();
        assert!(super::is_native_program(&appimage));
        fs::write(&appimage, b"#!/bin/sh\nexit 0\n").unwrap();
        assert!(!super::is_native_program(&appimage));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn directory_symlink_uses_target_metadata_and_retains_link_identity() {
        let root = tempfile::tempdir().expect("create symlink fixture");
        let target = root.path().join("target");
        let link = root.path().join("directory-link");
        fs::create_dir(&target).expect("create temporary target directory");
        if !create_symlink_fixture(&target, &link) {
            return;
        }

        let (metadata, is_symlink) = entry_metadata(&link).expect("read symlink metadata");

        assert!(metadata.is_dir());
        assert!(is_symlink);
    }

    #[test]
    fn broken_symlink_remains_a_symlink_and_is_not_a_directory() {
        let root = tempfile::tempdir().expect("create broken symlink fixture");
        let target = root.path().join("missing");
        let link = root.path().join("broken-link");
        if !create_symlink_fixture(&target, &link) {
            return;
        }

        let (metadata, is_symlink) = entry_metadata(&link).expect("read broken symlink metadata");

        assert!(!metadata.is_dir());
        assert!(is_symlink);
    }

    fn create_symlink_fixture(target: &Path, link: &Path) -> bool {
        match create_symlink(target, link) {
            Ok(()) => true,
            #[cfg(windows)]
            Err(error)
                if error.raw_os_error()
                    == Some(windows_sys::Win32::Foundation::ERROR_PRIVILEGE_NOT_HELD as i32) =>
            {
                eprintln!("Skipping symlink assertions: Windows denied symlink creation");
                false
            }
            Err(error) => panic!("create temporary symlink: {error}"),
        }
    }

    #[test]
    fn content_type_matches_file_metadata_contract() {
        assert_eq!(get_content_type("folder", true), "inode/directory");
        assert_eq!(get_content_type("photo.JPG", false), "image/jpeg");
        assert_eq!(
            get_content_type("unknown.ext", false),
            "application/octet-stream"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires setfacl, a non-root user and a filesystem with POSIX ACL support"]
    fn listing_reflects_inherited_acl_and_access_recovery() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("restricted");
        fs::write(root.path().join("readable"), "ok").unwrap();
        let acl = |path: &Path, rule: &str| {
            assert!(std::process::Command::new("setfacl")
                .args(["-m", rule])
                .arg(path)
                .status()
                .unwrap()
                .success());
        };
        acl(root.path(), "d:u::---,d:g::---,d:o::---,d:u:65534:---");
        fs::write(&path, "restricted").unwrap();
        let check = |readable| {
            let listing = list_directory(root.path().to_str().unwrap()).unwrap();
            assert!(listing.failures.is_empty());
            assert_eq!(listing.entries.len(), 2);
            assert!(listing.entries[0].is_readable);
            assert_eq!(listing.entries[1].is_readable, readable);
            assert!(!listing.entries[1].is_writable);
        };
        assert_eq!(fs::read(&path).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        check(false);
        acl(&path, "u::r--");
        assert_eq!(fs::read(&path).unwrap(), b"restricted");
        check(true);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sparse_provider_metadata_keeps_named_entries() {
        let info = gio::FileInfo::new();
        info.set_name("report");
        let entry = super::provider_metadata(&info, "smb://host/share", "smb://host/share/report".into());
        assert_eq!(entry.display_name, "report");
        assert!(entry.is_readable);
        assert!(!entry.is_directory);
        assert_eq!(entry.size, 0);
        assert!(entry.content_type.is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires strace fault injection via scripts/test-listing-fault.sh"]
    fn directory_listing_survives_getdents_error() {
        let root = std::env::var("SFM_LISTING_FIXTURE").unwrap();
        let listing = list_directory(&root).unwrap();
        assert_eq!(listing.failures.len(), 1);
        assert_eq!(listing.failures[0].path, root);
        assert!(!listing.entries.is_empty());
        for entry in listing.entries {
            assert_eq!(fs::read(entry.path).unwrap(), b"ok");
        }
    }

    #[cfg(unix)]
    #[test]
    fn lossy_names_are_marked_when_display_paths_collide() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-nonutf-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let invalid = root.join(OsString::from_vec(vec![b'b', b'a', b'd', b'-', 0xff]));
        let valid = root.join("bad-\u{fffd}");
        fs::write(&invalid, "invalid name").unwrap();
        fs::write(&valid, "valid name").unwrap();
        let invalid_entry = get_file(&invalid).unwrap();
        let valid_entry = get_file(&valid).unwrap();
        assert!(invalid_entry.is_lossy);
        assert!(!valid_entry.is_lossy);
        assert_eq!(invalid_entry.path, valid_entry.path);
        let listing = list_directory(root.to_str().unwrap()).unwrap();
        assert!(listing.failures.is_empty());
        assert_eq!(listing.entries.len(), 2);
        assert_eq!(listing.entries.iter().filter(|entry| entry.is_lossy).count(), 1);
        fs::create_dir(root.join(OsString::from_vec(vec![b'd', b'i', b'r', 0xff]))).unwrap();
        fs::create_dir(root.join("dir-safe")).unwrap();
        let prefix = root.join("dir");
        let expected = format!("{}/", root.join("dir-safe").display());
        assert_eq!(super::complete_directories(prefix.to_str().unwrap()).unwrap(), [expected]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn timestamps_floor_fractional_seconds_before_epoch() {
        assert_eq!(timestamp(UNIX_EPOCH - Duration::from_millis(1)), -1);
        assert_eq!(timestamp(UNIX_EPOCH - Duration::from_millis(1000)), -1);
        assert_eq!(timestamp(UNIX_EPOCH - Duration::from_millis(1001)), -2);
        assert_eq!(timestamp(UNIX_EPOCH + Duration::from_millis(999)), 0);
    }

    #[test]
    fn directory_listing_sorts_folders_and_keeps_real_file_metadata() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-listing-{nonce}"));
        fs::create_dir_all(root.join("Z-folder")).expect("create temporary folder");
        fs::write(root.join("b.txt"), "hello").expect("create temporary file");
        fs::write(root.join(".hidden"), "").expect("create temporary hidden file");
        for path in [root.join("missing"), root.join("b.txt")] {
            let error = list_directory(path.to_str().unwrap()).err().unwrap();
            assert_eq!(error.path, path.to_string_lossy());
            assert!(matches!(error.code, super::super::filesystem::FsErrorCode::NotFound
                | super::super::filesystem::FsErrorCode::InvalidInput));
        }

        let listing = list_directory(root.to_str().expect("UTF-8 temporary path"))
            .expect("list temporary directory");
        assert!(listing.failures.is_empty());
        assert_eq!(
            listing
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Z-folder", ".hidden", "b.txt"]
        );
        assert!(listing.entries[0].is_directory);
        assert!(listing.entries[1].is_hidden);
        assert_eq!(listing.entries[2].size, 5);
        assert_eq!(listing.entries[2].content_type, "text/plain");
        assert!(list_directory(root.join("missing").to_str().expect("UTF-8 path")).is_err());
        fs::remove_dir_all(root).expect("remove temporary fixture");
    }

    #[test]
    fn get_file_matches_listing_and_reports_missing_paths() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-metadata-{nonce}"));
        fs::create_dir_all(&root).expect("create temporary directory");
        let file = root.join("report.txt");
        fs::write(&file, "hello").expect("create temporary file");

        let metadata = get_file(&file).expect("read file metadata");
        let listing = list_directory(root.to_str().expect("UTF-8 temporary path"))
            .expect("list temporary directory");
        assert_eq!(metadata.name, "report.txt");
        assert_eq!(metadata.size, 5);
        assert_eq!(metadata.id, listing.entries[0].id);
        assert_eq!(metadata.location, listing.entries[0].location);
        assert!(get_file(&root.join("missing")).is_err());
        fs::remove_dir_all(root).expect("remove temporary fixture");
    }

    #[test]
    fn failed_entry_keeps_successful_siblings() {
        let mut entries = Vec::new();
        let mut failures = Vec::new();
        record_entry_result(
            &mut entries,
            &mut failures,
            "good.txt".to_owned(),
            Ok("good"),
        );
        record_entry_result(
            &mut entries,
            &mut failures,
            "unreadable.txt".to_owned(),
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
        );

        assert_eq!(entries, vec!["good"]);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].path, "unreadable.txt");
        assert_eq!(failures[0].message, "denied");
    }

    #[test]
    fn mkdir_uses_unique_names_without_replacing_existing_items() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-mkdir-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("New Folder"), "keep").unwrap();
        let created = mkdir(&root).unwrap();
        assert_eq!(created.file_name().unwrap(), "New Folder (1)");
        assert!(created.is_dir());
        assert_eq!(fs::read(root.join("New Folder")).unwrap(), b"keep");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concurrent_folder_creation_uses_distinct_names() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-mkdir-race-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let created = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..8).map(|_| scope.spawn(|| mkdir(&root))).collect();
            jobs.into_iter()
                .map(|job| job.join().unwrap().unwrap())
                .collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(created.len(), 8);
        assert!(created.iter().all(|path| path.is_dir()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rename_refuses_existing_destination_and_preserves_both_files() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-rename-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::write(&source, "source bytes").unwrap();
        fs::write(&destination, "destination bytes").unwrap();
        assert!(rename_noreplace(&source, &destination).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"source bytes");
        assert_eq!(fs::read(&destination).unwrap(), b"destination bytes");
        let renamed = root.join("renamed");
        rename_noreplace(&source, &renamed).unwrap();
        assert_eq!(fs::read(&renamed).unwrap(), b"source bytes");
        assert!(!source.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rename_moves_symlink_without_modifying_target() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-rename-link-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let target = root.join("target");
        let source = root.join("link");
        let destination = root.join("renamed-link");
        fs::write(&target, "target bytes").unwrap();
        std::os::unix::fs::symlink(&target, &source).unwrap();
        rename_noreplace(&source, &destination).unwrap();
        assert!(fs::symlink_metadata(&destination)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"target bytes");
        assert!(!source.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_refuses_dangling_symlink_destination() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-rename-broken-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source");
        let destination = root.join("existing-link");
        fs::write(&source, "source bytes").unwrap();
        std::os::unix::fs::symlink(root.join("missing"), &destination).unwrap();
        assert!(rename_noreplace(&source, &destination).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"source bytes");
        assert!(fs::symlink_metadata(&destination)
            .unwrap()
            .file_type()
            .is_symlink());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn concurrent_renames_do_not_replace_the_winner() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-rename-race-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        let first = root.join("first");
        let second = root.join("second");
        let destination = root.join("destination");
        fs::write(&first, "first bytes").unwrap();
        fs::write(&second, "second bytes").unwrap();
        let barrier = std::sync::Barrier::new(2);
        let (first_result, second_result) = std::thread::scope(|scope| {
            let first_job = scope.spawn(|| {
                barrier.wait();
                rename_noreplace(&first, &destination)
            });
            let second_job = scope.spawn(|| {
                barrier.wait();
                rename_noreplace(&second, &destination)
            });
            (first_job.join().unwrap(), second_job.join().unwrap())
        });
        assert_ne!(first_result.is_ok(), second_result.is_ok());
        if first_result.is_ok() {
            assert_eq!(fs::read(&destination).unwrap(), b"first bytes");
            assert_eq!(fs::read(&second).unwrap(), b"second bytes");
        } else {
            assert_eq!(fs::read(&destination).unwrap(), b"second bytes");
            assert_eq!(fs::read(&first).unwrap(), b"first bytes");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn entry_inspection_is_bounded_and_preserves_order_and_errors() {
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Barrier;

        let paths: Vec<_> = (0..40)
            .map(|index| PathBuf::from(index.to_string()))
            .collect();
        let barrier = Barrier::new(32);
        let active = AtomicUsize::new(0);
        let maximum = AtomicUsize::new(0);
        let results = inspect_entries(&paths, |path| {
            let index: usize = path
                .to_str()
                .expect("fixture path")
                .parse()
                .expect("fixture index");
            let count = active.fetch_add(1, Ordering::SeqCst) + 1;
            maximum.fetch_max(count, Ordering::SeqCst);
            if index < 32 {
                barrier.wait();
            }
            active.fetch_sub(1, Ordering::SeqCst);
            if index == 7 {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"))
            } else {
                Ok(index)
            }
        });

        assert_eq!(maximum.load(Ordering::SeqCst), 32);
        assert_eq!(results.len(), paths.len());
        for (index, result) in results.into_iter().enumerate() {
            if index == 7 {
                assert_eq!(
                    result.expect_err("failed entry").kind(),
                    io::ErrorKind::PermissionDenied
                );
            } else {
                assert_eq!(result.expect("readable entry"), index);
            }
        }
        assert!(inspect_entries::<usize>(&[], |_| unreachable!()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn perms_from_stats_follow_owner_mode_bits() {
        use std::os::unix::fs::PermissionsExt;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("efm-tauri-permissions-{nonce}"));
        fs::create_dir_all(&root).expect("create temporary directory");
        let file = root.join("readonly.txt");
        fs::write(&file, "fixture").expect("create temporary file");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o450))
            .expect("set owner and group permissions");
        let metadata = fs::metadata(&file).expect("read temporary file metadata");

        let flags = perms_from_stats(&file, &metadata);
        let permissions = get_file(&file).unwrap().unix_permissions.unwrap();
        fs::remove_dir_all(root).expect("remove temporary fixture");

        assert_eq!(flags, (true, false));
        assert_eq!(permissions.mode, 0o450);
    }
}
