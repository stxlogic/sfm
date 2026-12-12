use crate::copy_result::CopyResult;
use crate::windows_paths::{
    hold_directory, move_without_replace, open_entry, rename_open_without_replace,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_READ_ATTRIBUTES,
};

const PREFIX: &str = ".sfm-overwrite-";
const RECORD: &str = "recovery.json";

#[derive(Serialize, Deserialize)]
struct Recovery {
    name: String,
    expected: String,
}

pub fn version(path: &Path) -> io::Result<Option<String>> {
    match open_entry(path, FILE_READ_ATTRIBUTES) {
        Ok(file) => file_version(&file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn file_version(file: &File) -> io::Result<Option<String>> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || (info.nFileIndexHigh == 0 && info.nFileIndexLow == 0)
    {
        return Ok(None);
    }
    let words = [
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        info.ftCreationTime.dwHighDateTime,
        info.ftCreationTime.dwLowDateTime,
        info.ftLastWriteTime.dwHighDateTime,
        info.ftLastWriteTime.dwLowDateTime,
        info.nFileSizeHigh,
        info.nFileSizeLow,
        info.dwFileAttributes,
    ];
    Ok(Some(
        words.iter().map(|word| format!("{word:08x}")).collect(),
    ))
}

// Dropping this handle retains the backup for recovery. Only a committed
// copy explicitly discards it, using the same handle checked before rename.
pub struct Backup {
    original: File,
    stage: std::path::PathBuf,
}

impl Backup {
    pub fn discard(self) -> io::Result<()> {
        crate::delete_worker::delete_open_file(self.original)?;
        fs::remove_file(self.stage.join(RECORD))?;
        fs::remove_dir(self.stage)
    }
}

pub fn publish(
    source: Option<&Path>,
    destination: &Path,
    expected: &str,
    cancelled: &AtomicBool,
    build: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<Backup> {
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("Expected a destination name"))?;
    if let Some(source) = source {
        let source_version = version(source)?
            .ok_or_else(|| io::Error::other("Windows overwrite supports regular files"))?;
        if source_version == expected {
            return Err(io::Error::other("Cannot replace a file with itself"));
        }
    }
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    let staging = tempfile::Builder::new().prefix(PREFIX).tempdir_in(parent)?;
    let incoming = staging.path().join("incoming");
    build(&incoming)?;
    let mut journal = File::create(staging.path().join(RECORD))?;
    serde_json::to_writer(
        &mut journal,
        &Recovery {
            name: name.to_owned(),
            expected: expected.to_owned(),
        },
    )?;
    journal.flush()?;
    journal.sync_all()?;
    drop(journal);

    let old = open_entry(destination, DELETE | FILE_READ_ATTRIBUTES)?;
    if file_version(&old)?.as_deref() != Some(expected) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The destination changed since confirmation",
        ));
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let original = staging.path().join("original");
    rename_open_without_replace(&old, &original)?;
    // From this point on, the work directory holds user data, even if publication fails.
    let stage = staging.keep();
    if let Err(error) = move_without_replace(&incoming, destination) {
        drop(old);
        let restored = move_without_replace(&original, destination).is_ok();
        let status = if restored {
            "The original was restored."
        } else {
            "The original is held at"
        };
        let location = if restored {
            String::new()
        } else {
            format!(" {}.", original.display())
        };
        return Err(io::Error::other(format!("{error}. {status}{location}")));
    }
    Ok(Backup {
        original: old,
        stage,
    })
}

pub fn recover(parent: &Path, cancelled: &AtomicBool, result: &mut CopyResult) -> io::Result<()> {
    for entry in fs::read_dir(parent)?.take(100_000) {
        if cancelled.load(Ordering::Acquire) {
            break;
        }
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let stage = entry.path();
        let attempt = (|| -> io::Result<()> {
            let _stage = hold_directory(&stage, cancelled)?;
            let record = open_entry(
                &stage.join(RECORD),
                windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ,
            )?;
            if file_version(&record)?.is_none() || record.metadata()?.len() > 4096 {
                return Ok(());
            }
            let recovery: Recovery = serde_json::from_reader(record.take(4096))?;
            crate::validate_entry_name(&recovery.name).map_err(io::Error::other)?;
            // A successful publication consumes incoming. Never resurrect a committed backup.
            if version(&stage.join("incoming"))?.is_none() {
                return Ok(());
            }
            let destination = parent.join(recovery.name);
            match fs::symlink_metadata(&destination) {
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let original = stage.join("original");
            let file = match open_entry(&original, DELETE | FILE_READ_ATTRIBUTES) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            };
            if file_version(&file)?.as_deref() != Some(&recovery.expected) {
                return Err(io::Error::other(
                    "The retained original does not match the recovery record",
                ));
            }
            rename_open_without_replace(&file, &destination)?;
            result.recovery.push(format!(
                "Restored {} from an interrupted overwrite.",
                destination.display()
            ));
            result.changed_destinations.push(destination);
            Ok(())
        })();
        if let Err(error) = attempt {
            if !cancelled.load(Ordering::Acquire) {
                result.recovery.push(format!(
                    "Could not check overwrite recovery in {}: {error}",
                    stage.display()
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_an_interrupted_overwrite_only_when_the_name_is_vacant() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let parent = fixture.path();
        let target = parent.join("Report.txt");
        fs::write(&target, b"original")?;
        let stage = tempfile::Builder::new().prefix(PREFIX).tempdir_in(parent)?;
        let original = stage.path().join("original");
        let expected = version(&target)?.unwrap();
        serde_json::to_writer(
            File::create(stage.path().join(RECORD))?,
            &Recovery {
                name: "Report.txt".into(),
                expected,
            },
        )?;
        fs::write(stage.path().join("incoming"), b"incoming")?;
        move_without_replace(&target, &original)?;
        fs::write(&target, b"another writer")?;
        let mut result = CopyResult::default();
        let cancelled = AtomicBool::new(false);
        recover(parent, &cancelled, &mut result)?;
        assert!(result.recovery.is_empty());
        assert_eq!(fs::read(&target)?, b"another writer");
        fs::remove_file(&target)?;
        recover(parent, &cancelled, &mut result)?;
        assert_eq!(result.recovery.len(), 1);
        assert_eq!(fs::read(&target)?, b"original");
        Ok(())
    }
}
