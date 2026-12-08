use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{
    FileRenameInfo, GetFileType, MoveFileExW, SetFileInformationByHandle, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_READ,
    FILE_TYPE_DISK, FILE_TYPE_REMOTE,
};

pub fn open_entry(path: &Path, access: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if unsafe { GetFileType(file.as_raw_handle()) } & !FILE_TYPE_REMOTE != FILE_TYPE_DISK {
        return Err(io::Error::other("Expected a filesystem entry"));
    }
    Ok(file)
}

pub fn is_drive_path(path: &Path) -> bool {
    matches!(path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

fn is_share_path(path: &Path) -> bool {
    matches!(path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share)
            if !host.is_empty() && !share.is_empty()
                && !share.eq_ignore_ascii_case("pipe")
                && !share.eq_ignore_ascii_case("mailslot")))
}

pub fn validate_filesystem_path(parent: &Path) -> io::Result<()> {
    if !parent.is_absolute() || (!is_drive_path(parent) && !is_share_path(parent)) {
        return Err(io::Error::other(
            "Expected a Windows drive or SMB share path",
        ));
    }
    for component in parent.components().skip(1) {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                crate::validate_entry_name(&name.to_string_lossy()).map_err(io::Error::other)?;
            }
            _ => {
                return Err(io::Error::other(
                    "Expected a normalized Windows filesystem path",
                ))
            }
        }
    }

    Ok(())
}

pub fn hold_directory(parent: &Path, cancelled: &AtomicBool) -> io::Result<Vec<File>> {
    validate_filesystem_path(parent)?;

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

pub fn staged_file(destination: &Path, prefix: &str) -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(prefix)
        .make_in(destination, |path| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .attributes(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_TEMPORARY)
                .open(path)
        })
}

pub fn move_without_replace(source: &Path, target: &Path) -> io::Result<()> {
    let source: Vec<u16> = source.as_os_str().encode_wide().chain([0]).collect();
    let target: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn rename_open_without_replace(file: &File, target: &Path) -> io::Result<()> {
    let name: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
    let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let length = (header + size_of_val(name.as_slice())).max(size_of::<FILE_RENAME_INFO>());
    let mut storage = vec![0usize; length.div_ceil(size_of::<usize>())];
    let buffer = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    let ok = unsafe {
        (*buffer).FileNameLength = (size_of_val(name.as_slice()) - size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            storage.as_mut_ptr().cast::<u8>().add(header).cast(),
            name.len(),
        );
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            buffer.cast(),
            length as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_share_roots_and_subfolders_without_drive_letters() {
        for path in [
            r"\\server-pi3\Projects",
            r"\\server-pi3\Projects\Folder",
            r"\\?\UNC\server-pi3\Projects\Folder",
        ] {
            assert!(validate_filesystem_path(Path::new(path)).is_ok(), "{path}");
        }
        for path in [
            r"\\server-pi3",
            r"C:Folder",
            r"\\.\C:\Folder",
            r"\\server-pi3\Projects\..\Other",
            r"\\server-pi3\PIPE\name",
            r"\\server-pi3\mailslot\name",
        ] {
            assert!(validate_filesystem_path(Path::new(path)).is_err(), "{path}");
        }
    }
}
