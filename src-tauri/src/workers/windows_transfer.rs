use crate::copy_result::{CopyFailure, CopyResult};
use crate::windows_paths::{hold_directory, move_without_replace, open_entry, staged_file};
use std::fs::{self, FileTimes};
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::ERROR_NOT_SAME_DEVICE,
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_READ},
};

pub fn run(
    sources: &[String],
    destination: &Path,
    move_sources: bool,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64),
) -> io::Result<CopyResult> {
    let _destination = hold_directory(destination, cancelled)?;
    let mut result = CopyResult::default();
    let mut bytes = 0u64;
    let mut last_update = Instant::now();
    progress(0, 0);
    for (index, source) in sources.iter().enumerate() {
        if cancelled.load(Ordering::Acquire) {
            break;
        }
        let outcome = transfer(
            Path::new(source),
            destination,
            move_sources,
            cancelled,
            |written| {
                bytes = bytes.saturating_add(written);
                if last_update.elapsed().as_millis() >= 100 {
                    progress(index, bytes);
                    last_update = Instant::now();
                }
            },
        );
        match outcome {
            Ok(path) => {
                if move_sources {
                    result.moved_sources.push(source.clone());
                }
                result.completed.push(path.to_string_lossy().into_owned());
                result.changed_destinations.push(path);
            }
            Err(error)
                if error.kind() == io::ErrorKind::Interrupted
                    && cancelled.load(Ordering::Acquire) =>
            {
                break
            }
            Err(error) => result.failures.push(CopyFailure {
                source: source.clone(),
                message: error.to_string(),
            }),
        }
        progress(index + 1, bytes);
    }
    result.cancelled = cancelled.load(Ordering::Acquire);
    Ok(result)
}

fn transfer(
    source: &Path,
    destination: &Path,
    move_source: bool,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<PathBuf> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("Expected a file or folder name"))?;
    crate::validate_entry_name(name).map_err(io::Error::other)?;
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Expected a source folder"))?;
    let _source_parent = hold_directory(parent, cancelled)?;
    let target = destination.join(name);
    if move_source {
        move_without_replace(source, &target).map_err(|error| {
            if error.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) {
                io::Error::other(
                    "Moving across drives or shares is unavailable. Copy the file instead.",
                )
            } else {
                error
            }
        })?;
        return Ok(target);
    }

    match fs::symlink_metadata(&target) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "The copy destination already exists",
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut file = open_entry(source, FILE_GENERIC_READ)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Windows copy supports regular files"));
    }
    let mut staged = staged_file(destination, ".sfm-copy-")?;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let length = file.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        staged.write_all(&buffer[..length])?;
        written(length as u64);
    }
    if let Ok(modified) = metadata.modified() {
        staged
            .as_file()
            .set_times(FileTimes::new().set_modified(modified))?;
    }
    staged.as_file().sync_all()?;
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    staged
        .persist_noclobber(&target)
        .map_err(|error| error.error)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_then_moves_a_file_without_overwriting_the_destination() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let target_folder = root.path().join("Folder");
        fs::create_dir(&target_folder)?;
        let source = root.path().join("Report.txt");
        let target = target_folder.join("Report.txt");
        fs::write(&source, b"report contents")?;
        let sources = [source.to_string_lossy().into_owned()];
        let cancelled = AtomicBool::new(false);

        let copy = run(&sources, &target_folder, false, &cancelled, |_, _| {})?;
        assert_eq!(copy.changed_destinations, std::slice::from_ref(&target));
        assert!(copy.moved_sources.is_empty());
        assert_eq!(fs::read(&source)?, b"report contents");
        assert_eq!(fs::read(&target)?, b"report contents");

        fs::write(&target, b"existing contents")?;
        let collision = run(&sources, &target_folder, true, &cancelled, |_, _| {})?;
        assert_eq!(collision.failures.len(), 1);
        assert!(collision.moved_sources.is_empty());
        assert_eq!(fs::read(&target)?, b"existing contents");
        assert_eq!(fs::read(&source)?, b"report contents");

        fs::remove_file(&target)?;
        let moved = run(&sources, &target_folder, true, &cancelled, |_, _| {})?;
        assert_eq!(moved.moved_sources, sources);
        assert_eq!(moved.changed_destinations, std::slice::from_ref(&target));
        assert!(!source.exists());
        assert_eq!(fs::read(&target)?, b"report contents");
        Ok(())
    }
}
