use crate::copy_result::{CopyConflict, CopyFailure, CopyResult};
use crate::windows_paths::{
    hold_directory, move_without_replace, open_entry, rename_open_without_replace, staged_file,
};
use crate::windows_replace;
use std::fs::{self, FileTimes};
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::ERROR_NOT_SAME_DEVICE,
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES,
    },
};

pub fn run(
    sources: &[String],
    destination: &Path,
    overwrites: &[CopyConflict],
    move_sources: bool,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64),
) -> io::Result<CopyResult> {
    let _destination = hold_directory(destination, cancelled)?;
    let mut result = CopyResult::default();
    windows_replace::recover(destination, cancelled, &mut result)?;
    let mut bytes = 0u64;
    let mut last_update = Instant::now();
    progress(0, 0);
    for (index, source) in sources.iter().enumerate() {
        if cancelled.load(Ordering::Acquire) {
            break;
        }
        let path = Path::new(source);
        let mut report = |written| {
            bytes = bytes.saturating_add(written);
            if last_update.elapsed().as_millis() >= 100 {
                progress(index, bytes);
                last_update = Instant::now();
            }
        };
        let outcome = (|| {
            let target = copy_destination(path, destination, move_sources)?;
            if let Some(expected) = windows_replace::version(&target)? {
                let output = target.to_string_lossy().into_owned();
                if overwrites.iter().any(|choice| {
                    choice.source == *source
                        && choice.destination == output
                        && choice.expected == expected
                }) {
                    let cleanup = overwrite(
                        path,
                        &target,
                        &expected,
                        move_sources,
                        cancelled,
                        &mut report,
                    );
                    match cleanup {
                        Ok(cleanup) => return Ok(Some((target, cleanup))),
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                            if let Some(expected) = windows_replace::version(&target)? {
                                result.conflicts.push(CopyConflict {
                                    source: source.clone(),
                                    destination: output,
                                    expected,
                                });
                                return Ok(None);
                            }
                            return Err(error);
                        }
                        Err(error) => return Err(error),
                    }
                }
                result.conflicts.push(CopyConflict {
                    source: source.clone(),
                    destination: output,
                    expected,
                });
                return Ok(None);
            }
            transfer_to(path, &target, move_sources, cancelled, &mut report).map(Some)
        })();
        match outcome {
            Ok(Some((path, cleanup))) => {
                if let Some(message) = cleanup {
                    result.review_sources.push(source.clone());
                    result.failures.push(CopyFailure {
                        source: source.clone(),
                        message,
                    });
                } else if move_sources {
                    result.moved_sources.push(source.clone());
                }
                result.completed.push(path.to_string_lossy().into_owned());
                result.changed_destinations.push(path);
            }
            Ok(None) => {}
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

fn source_name(source: &Path) -> io::Result<&str> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("Expected a file or folder name"))?;
    crate::validate_entry_name(name).map_err(io::Error::other)?;
    Ok(name)
}

fn copy_destination(source: &Path, destination: &Path, move_source: bool) -> io::Result<PathBuf> {
    let name = source_name(source)?;
    let original = destination.join(name);
    if move_source || !same_directory(source, destination)? || !path_exists(&original)? {
        return Ok(original);
    }

    let name_path = Path::new(name);
    let stem = name_path.file_stem().unwrap_or(name_path.as_os_str());
    let extension = name_path.extension();
    for index in 1..100_000 {
        let mut duplicate = stem.to_os_string();
        duplicate.push(format!(" (Copy {index})"));
        if let Some(extension) = extension {
            duplicate.push(".");
            duplicate.push(extension);
        }
        let candidate = destination.join(duplicate);
        if !path_exists(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No available copy name",
    ))
}

fn same_directory(source: &Path, destination: &Path) -> io::Result<bool> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Expected a source folder"))?;
    if parent == destination {
        return Ok(true);
    }
    if !parent
        .to_string_lossy()
        .eq_ignore_ascii_case(&destination.to_string_lossy())
    {
        return Ok(false);
    }
    Ok(parent.canonicalize()? == destination.canonicalize()?)
}

fn path_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn transfer(
    source: &Path,
    destination: &Path,
    move_source: bool,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<(PathBuf, Option<String>)> {
    let name = source_name(source)?;
    transfer_to(
        source,
        &destination.join(name),
        move_source,
        cancelled,
        &mut written,
    )
}

fn transfer_to(
    source: &Path,
    target: &Path,
    move_source: bool,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<(PathBuf, Option<String>)> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Expected a source folder"))?;
    let _source_parent = hold_directory(parent, cancelled)?;
    if move_source {
        let entry = open_entry(source, DELETE | FILE_READ_ATTRIBUTES)?;
        if cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let renamed = rename_open_without_replace(&entry, target);
        drop(entry);
        let cleanup = match renamed {
            Ok(()) => None,
            Err(error) if error.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {
                copy_then_remove(source, target, cancelled, &mut written)?
            }
            Err(error) => return Err(error),
        };
        return Ok((target.to_path_buf(), cleanup));
    }
    copy_source(source, target, cancelled, &mut written)?;
    Ok((target.to_path_buf(), None))
}

fn overwrite(
    source: &Path,
    target: &Path,
    expected: &str,
    moving: bool,
    cancelled: &AtomicBool,
    written: &mut impl FnMut(u64),
) -> io::Result<Option<String>> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Expected a source folder"))?;
    let _source = hold_directory(parent, cancelled)?;
    let plan = moving
        .then(|| scan_for_move(source, cancelled))
        .transpose()?;
    let backup = windows_replace::publish(Some(source), target, expected, cancelled, |incoming| {
        copy_file(source, incoming, cancelled, written)
    })?;
    match plan {
        Some(plan) => {
            drop(backup);
            finish_move(plan, source, target, cancelled)
        }
        None => Ok(backup.discard().err().map(|error| {
            format!(
                "Copied {} but could not remove the overwrite backup: {error}",
                target.display()
            )
        })),
    }
}

fn copy_source(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
    written: &mut impl FnMut(u64),
) -> io::Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir() {
        copy_folder(source, target, cancelled, written)
    } else {
        copy_file(source, target, cancelled, written)
    }
}

fn copy_then_remove(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
    written: &mut impl FnMut(u64),
) -> io::Result<Option<String>> {
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    let _destination = hold_directory(destination, cancelled)?;
    let plan = scan_for_move(source, cancelled)?;
    copy_source(source, target, cancelled, written)?;
    finish_move(plan, source, target, cancelled)
}

fn scan_for_move(
    source: &Path,
    cancelled: &AtomicBool,
) -> io::Result<crate::delete_worker::DeletePlan> {
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Expected a source folder"))?;
    let plan = crate::delete_worker::scan(
        parent,
        &[source_name(source)?.to_owned()],
        cancelled,
        |_| {},
    )?;
    plan.ensure_scanned()?;
    Ok(plan)
}

fn finish_move(
    plan: crate::delete_worker::DeletePlan,
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
) -> io::Result<Option<String>> {
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    let name = source_name(source)?;
    let result = plan.execute_with_destination(Some(destination), cancelled, |_, _| {});
    if result.completed.iter().any(|completed| completed == name) {
        return Ok(None);
    }
    let detail = result
        .failures
        .first()
        .map(|failure| failure.message.as_str())
        .unwrap_or("Source cleanup was cancelled");
    Ok(Some(format!(
        "A copy was published at {}. Review the source before retrying. {detail}",
        target.display()
    )))
}

fn copy_folder(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<()> {
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    if destination
        .canonicalize()?
        .starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other("A folder cannot be copied into itself"));
    }
    let staging = tempfile::Builder::new()
        .prefix(".sfm-copy-")
        .tempdir_in(destination)?;
    let mut remaining = 100_000;
    copy_folder_contents(
        source,
        staging.path(),
        cancelled,
        &mut written,
        0,
        &mut remaining,
    )?;
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    move_without_replace(staging.path(), target)?;
    let _ = staging.keep();
    Ok(())
}

fn copy_folder_contents(
    source: &Path,
    staging: &Path,
    cancelled: &AtomicBool,
    written: &mut impl FnMut(u64),
    depth: usize,
    remaining: &mut usize,
) -> io::Result<()> {
    if depth >= 128 {
        return Err(io::Error::other("Folder copy exceeds the depth limit"));
    }
    let directory = open_entry(source, FILE_READ_ATTRIBUTES)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Expected a folder outside reparse points"));
    }
    for child in fs::read_dir(source)? {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("Folder copy exceeds the entry limit"))?;
        let child = child?;
        let name = child.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| io::Error::other("Unsupported entry name"))?;
        crate::validate_entry_name(name).map_err(io::Error::other)?;
        let target = staging.join(name);
        if child.file_type()?.is_dir() {
            fs::create_dir(&target)?;
            copy_folder_contents(
                &child.path(),
                &target,
                cancelled,
                written,
                depth + 1,
                remaining,
            )?;
        } else {
            copy_file(&child.path(), &target, cancelled, &mut *written)?;
        }
    }
    Ok(())
}

// The caller holds the source and destination directories until publication.
pub(crate) fn copy_file(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<()> {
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
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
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
        .persist_noclobber(target)
        .map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires SFM_TEST_SECOND_VOLUME on a writable Windows volume separate from TEMP"]
    fn cross_volume_move_preserves_sources_on_conflict_and_cancellation() -> io::Result<()> {
        let second_volume = std::env::var_os("SFM_TEST_SECOND_VOLUME").ok_or_else(|| {
            io::Error::other("Set SFM_TEST_SECOND_VOLUME to a writable directory")
        })?;
        let root = tempfile::tempdir()?;
        let destination = tempfile::tempdir_in(second_volume)?;
        let source = root.path().join("Source");
        let target = destination.path().join("Source");
        let relative = "Nested/report.txt";
        let bytes = b"cross-volume test";
        fs::create_dir_all(source.join("Nested"))?;
        fs::write(source.join(relative), bytes)?;
        let entry = open_entry(&source, DELETE | FILE_READ_ATTRIBUTES)?;
        let rename = rename_open_without_replace(&entry, &target).unwrap_err();
        drop(entry);
        assert_eq!(rename.raw_os_error(), Some(ERROR_NOT_SAME_DEVICE as i32));

        let sources = [source.to_string_lossy().into_owned()];
        let cancelled = AtomicBool::new(false);
        fs::write(&target, b"keep")?;
        let conflict = run(
            &sources,
            destination.path(),
            &[],
            true,
            &cancelled,
            |_, _| {},
        )?;
        assert_eq!(conflict.conflicts.len(), 1);
        assert!(conflict.moved_sources.is_empty());
        assert_eq!(fs::read(&target)?, b"keep");
        assert_eq!(fs::read(source.join(relative))?, bytes);
        fs::remove_file(&target)?;

        let interrupted = transfer(&source, destination.path(), true, &cancelled, |_| {
            cancelled.store(true, Ordering::Release);
        })
        .unwrap_err();
        assert_eq!(interrupted.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(source.join(relative))?, bytes);
        assert_eq!(fs::read_dir(destination.path())?.count(), 0);

        cancelled.store(false, Ordering::Release);
        let moved = run(
            &sources,
            destination.path(),
            &[],
            true,
            &cancelled,
            |_, _| {},
        )?;
        if let Some(failure) = moved.failures.first() {
            panic!("Cross-volume move failed: {}", failure.message);
        }
        assert_eq!(moved.moved_sources, sources);
        assert_eq!(fs::read(target.join(relative))?, bytes);
        assert!(!source.exists());
        Ok(())
    }

    #[test]
    fn staged_move_verifies_and_removes_a_nested_source() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("Source");
        let destination = root.path().join("Destination");
        fs::create_dir_all(source.join("Nested"))?;
        fs::create_dir(&destination)?;
        fs::write(source.join("Nested/report.txt"), b"report")?;
        let target = destination.join("Source");
        let cancelled = AtomicBool::new(false);
        assert_eq!(
            copy_then_remove(&source, &target, &cancelled, &mut |_| {})?,
            None
        );
        assert!(!source.exists());
        assert_eq!(fs::read(target.join("Nested/report.txt"))?, b"report");
        Ok(())
    }

    #[test]
    fn staged_move_keeps_source_when_named_stream_is_present() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source.txt");
        let destination = root.path().join("Destination");
        fs::create_dir(&destination)?;
        fs::write(&source, b"report")?;
        fs::write(source.with_file_name("source.txt:Extra"), b"extra")?;
        let target = destination.join("source.txt");
        let cancelled = AtomicBool::new(false);
        let review = copy_then_remove(&source, &target, &cancelled, &mut |_| {})?;
        assert!(
            review.is_some(),
            "named streams must prevent source cleanup"
        );
        assert_eq!(
            fs::read(source.with_file_name("source.txt:Extra"))?,
            b"extra"
        );
        assert_eq!(fs::read(target)?, b"report");
        Ok(())
    }

    #[test]
    fn copies_a_nested_folder_and_refuses_self_copy() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("Source");
        let nested = source.join("Nested");
        let destination = root.path().join("Destination");
        fs::create_dir_all(&nested)?;
        fs::create_dir(&destination)?;
        fs::write(nested.join("Report.txt"), b"report")?;
        let sources = [source.to_string_lossy().into_owned()];
        let cancelled = AtomicBool::new(false);
        let invalid = run(&sources, &nested, &[], false, &cancelled, |_, _| {})?;
        assert_eq!(invalid.failures.len(), 1);
        assert!(!nested.join("Source").exists());
        let copy = run(&sources, &destination, &[], false, &cancelled, |_, _| {})?;
        if let Some(failure) = copy.failures.first() {
            panic!("Folder copy failed: {}", failure.message);
        }
        assert_eq!(
            fs::read(destination.join("Source/Nested/Report.txt"))?,
            b"report"
        );
        assert_eq!(fs::read(nested.join("Report.txt"))?, b"report");
        let collision = run(&sources, &destination, &[], false, &cancelled, |_, _| {})?;
        assert_eq!(collision.failures.len(), 1);
        assert_eq!(fs::read_dir(destination)?.count(), 1);
        Ok(())
    }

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

        let copy = run(&sources, &target_folder, &[], false, &cancelled, |_, _| {})?;
        assert_eq!(copy.changed_destinations, std::slice::from_ref(&target));
        assert!(copy.moved_sources.is_empty());
        assert_eq!(fs::read(&source)?, b"report contents");
        assert_eq!(fs::read(&target)?, b"report contents");

        fs::write(&target, b"existing contents")?;
        let collision = run(&sources, &target_folder, &[], true, &cancelled, |_, _| {})?;
        assert_eq!(collision.conflicts.len(), 1);
        assert!(collision.moved_sources.is_empty());
        assert_eq!(fs::read(&target)?, b"existing contents");
        assert_eq!(fs::read(&source)?, b"report contents");

        fs::remove_file(&target)?;
        let moved = run(&sources, &target_folder, &[], true, &cancelled, |_, _| {})?;
        assert_eq!(moved.moved_sources, sources);
        assert_eq!(moved.changed_destinations, std::slice::from_ref(&target));
        assert!(!source.exists());
        assert_eq!(fs::read(&target)?, b"report contents");
        Ok(())
    }

    #[test]
    fn same_directory_copies_use_unique_names_for_files_and_folders() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source_file = root.path().join("Archive.txt");
        let first_file_copy = root.path().join("Archive (Copy 1).txt");
        let source_folder = root.path().join("Folder");
        let first_folder_copy = root.path().join("Folder (Copy 1)");
        fs::write(&source_file, b"archive")?;
        fs::write(&first_file_copy, b"existing copy")?;
        fs::create_dir(&source_folder)?;
        fs::write(source_folder.join("Report.txt"), b"report")?;
        fs::create_dir(&first_folder_copy)?;
        let sources = [
            source_file.to_string_lossy().into_owned(),
            source_folder.to_string_lossy().into_owned(),
        ];
        let cancelled = AtomicBool::new(false);

        let copied = run(&sources, root.path(), &[], false, &cancelled, |_, _| {})?;

        let second_file_copy = root.path().join("Archive (Copy 2).txt");
        let second_folder_copy = root.path().join("Folder (Copy 2)");
        if let Some(failure) = copied.failures.first() {
            panic!("{}", failure.message);
        }
        assert_eq!(
            copied.changed_destinations,
            vec![second_file_copy.clone(), second_folder_copy.clone()]
        );
        assert_eq!(fs::read(&source_file)?, b"archive");
        assert_eq!(fs::read(&first_file_copy)?, b"existing copy");
        assert_eq!(fs::read(&second_file_copy)?, b"archive");
        assert_eq!(fs::read(source_folder.join("Report.txt"))?, b"report");
        assert_eq!(fs::read(second_folder_copy.join("Report.txt"))?, b"report");
        Ok(())
    }

    #[test]
    fn copy_overwrite_requires_current_confirmation_and_removes_the_backup() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("Report.txt");
        let destination = root.path().join("Destination");
        let target = destination.join("Report.txt");
        fs::create_dir(&destination)?;
        fs::write(&source, b"replacement")?;
        fs::write(&target, b"old")?;
        let sources = [source.to_string_lossy().into_owned()];
        let cancelled = AtomicBool::new(false);
        let conflict = run(&sources, &destination, &[], false, &cancelled, |_, _| {})?;
        assert_eq!(conflict.conflicts.len(), 1);
        fs::write(&target, b"changed original")?;
        let changed = run(
            &sources,
            &destination,
            &conflict.conflicts,
            false,
            &cancelled,
            |_, _| {},
        )?;
        assert_eq!(changed.conflicts.len(), 1);
        assert_eq!(fs::read(&target)?, b"changed original");
        let copied = run(
            &sources,
            &destination,
            &changed.conflicts,
            false,
            &cancelled,
            |_, _| {},
        )?;
        assert!(
            copied.failures.is_empty(),
            "{}",
            copied
                .failures
                .first()
                .map(|failure| failure.message.as_str())
                .unwrap_or("")
        );
        assert_eq!(fs::read(&target)?, b"replacement");
        assert_eq!(fs::read(&source)?, b"replacement");
        assert_eq!(fs::read_dir(&destination)?.count(), 1);
        fs::remove_file(&target)?;
        let mut recovery = CopyResult::default();
        windows_replace::recover(&destination, &cancelled, &mut recovery)?;
        assert!(
            !target.exists(),
            "committed backup must not be restored after an intentional deletion"
        );
        Ok(())
    }
}
