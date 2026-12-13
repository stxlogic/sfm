#[cfg(windows)]
use std::fs;
use std::fs::Metadata;
use std::path::Path;

/**
 * Determines the MIME content type based on the file name and directory status.
 *
 * # Arguments
 * * `name` - The name of the file.
 * * `is_directory` - Whether the path is a directory.
 *
 * # Returns
 * * A string representing the MIME content type.
 */
pub(super) fn get_content_type(name: &str, is_directory: bool) -> String {
    if is_directory {
        return "inode/directory".to_owned();
    }

    let extension = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "txt" => "text/plain",
        "md" => "text/markdown",
        "json" => "application/json",
        "js" | "mjs" | "cjs" => "text/javascript",
        "ts" => "text/x-typescript",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "xml" => "application/xml",
        "csv" => "text/csv",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "ico" => "image/vnd.microsoft.icon",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "exe" => "application/x-msdownload",
        "sh" => "application/x-sh",
        _ => "application/octet-stream",
    };
    mime.to_owned()
}

/**
 * Determines the read and write permissions for a file or directory on Unix systems.
 *
 * # Arguments
 * * `_path` - The path to the file or directory.
 * * `metadata` - The metadata of the file or directory.
 *
 * # Returns
 * * A tuple `(readable, writable)` indicating the permissions.
 */
#[cfg(unix)]
pub(super) fn perms_from_stats(_path: &Path, metadata: &Metadata) -> (bool, bool) {
    use std::os::unix::fs::MetadataExt;

    let uid = unsafe { libc::getuid() };
    let gid = unsafe { libc::getgid() };
    let group_count = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
    let mut groups = if group_count > 0 {
        vec![0; group_count as usize]
    } else {
        Vec::new()
    };
    if !groups.is_empty() {
        let actual_count = unsafe { libc::getgroups(group_count, groups.as_mut_ptr()) };
        if actual_count > 0 {
            groups.truncate(actual_count as usize);
        } else {
            groups.clear();
        }
    }

    let mode = metadata.mode();
    let bits = if metadata.uid() == uid {
        (mode >> 6) & 7
    } else if metadata.gid() == gid || groups.contains(&metadata.gid()) {
        (mode >> 3) & 7
    } else {
        mode & 7
    };
    (bits & 4 != 0, bits & 2 != 0)
}

/**
 * Determines the read and write permissions for a file or directory on Windows systems.
 *
 * # Arguments
 * * `path` - The path to the file or directory.
 * * `metadata` - The metadata of the file or directory.
 *
 * # Returns
 * * A tuple `(readable, writable)` indicating the permissions.
 */
#[cfg(windows)]
pub(super) fn perms_from_stats(path: &Path, metadata: &Metadata) -> (bool, bool) {
    if metadata.is_dir() {
        use windows_sys::Win32::Storage::FileSystem::FILE_ADD_FILE;

        // Windows uses the read-only attribute on folders without restricting file creation.
        (
            fs::read_dir(path).is_ok(),
            probe_windows_access(path, FILE_ADD_FILE) != Some(false),
        )
    } else {
        (
            fs::File::open(path).is_ok(),
            !metadata.permissions().readonly(),
        )
    }
}

#[cfg(windows)]
#[derive(serde::Serialize)]
pub struct WindowsAccess {
    pub read: Option<bool>,
    pub write: Option<bool>,
    pub delete: Option<bool>,
}

#[cfg(windows)]
pub fn windows_access(path: &Path) -> WindowsAccess {
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_APPEND_DATA, FILE_READ_DATA, FILE_WRITE_DATA,
    };

    WindowsAccess {
        read: probe_windows_access(path, FILE_READ_DATA),
        write: probe_windows_access(path, FILE_WRITE_DATA | FILE_APPEND_DATA),
        delete: probe_windows_access(path, DELETE),
    }
}

#[cfg(windows)]
fn probe_windows_access(path: &Path, rights: u32) -> Option<bool> {
    use std::io::ErrorKind;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    // These access masks are read/list and write/create on files and directories respectively.
    // Opening an existing entry with those rights asks Windows and the share server to authorize it.
    match fs::OpenOptions::new()
        .access_mode(rights)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
    {
        Ok(_) => Some(true),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Some(false),
        Err(_) => None,
    }
}

#[cfg(all(test, windows))]
#[test]
fn readonly_attribute_blocks_file_writes_but_not_file_creation() -> std::io::Result<()> {
    let fixture = tempfile::tempdir()?;
    let folder = fixture.path().join("Folder");
    fs::create_dir(&folder)?;
    let mut folder_permissions = fs::metadata(&folder)?.permissions();
    folder_permissions.set_readonly(true);
    fs::set_permissions(&folder, folder_permissions)?;
    let file = folder.join("Report.txt");
    fs::write(&file, b"report")?;
    let mut file_permissions = fs::metadata(&file)?.permissions();
    file_permissions.set_readonly(true);
    fs::set_permissions(&file, file_permissions)?;

    let folder_metadata = fs::metadata(&folder)?;
    let file_metadata = fs::metadata(&file)?;
    let folder_writable = perms_from_stats(&folder, &folder_metadata).1;
    let file_writable = perms_from_stats(&file, &file_metadata).1;
    for (path, metadata) in [(&file, &file_metadata), (&folder, &folder_metadata)] {
        let mut permissions = metadata.permissions();
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
    }

    assert!(folder_metadata.permissions().readonly());
    assert!(folder_writable);
    assert!(!file_writable);
    Ok(())
}
