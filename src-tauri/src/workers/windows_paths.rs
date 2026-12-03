use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileType, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_TYPE_DISK,
};

pub fn open_entry(path: &Path, access: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK {
        return Err(io::Error::other("Expected a filesystem entry"));
    }
    Ok(file)
}

pub fn hold_directory(parent: &Path, cancelled: &AtomicBool) -> io::Result<Vec<File>> {
    if !matches!(
        parent.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    ) {
        return Err(io::Error::other("Expected a Windows drive-letter path"));
    }
    for component in parent.components().skip(1) {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                crate::validate_entry_name(&name.to_string_lossy()).map_err(io::Error::other)?;
            }
            _ => {
                return Err(io::Error::other(
                    "Expected a normalized Windows folder path",
                ))
            }
        }
    }

    // Hold each ancestor without delete sharing so path resolution stays anchored.
    let paths: Vec<_> = parent.ancestors().filter(|path| path.has_root()).collect();
    let mut ancestors = Vec::with_capacity(paths.len());
    for path in paths.into_iter().rev() {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let file = open_entry(path, FILE_READ_ATTRIBUTES)?;
        let metadata = file.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("Expected a folder outside reparse points"));
        }
        ancestors.push(file);
    }
    Ok(ancestors)
}
