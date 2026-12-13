use crate::copy_result::{CopyConflict, CopyFailure, CopyResult};
use crate::windows_paths::{hold_directory, open_entry, rename_open_without_replace, staged_file};
use crate::windows_replace;
use std::fs::{self, FileTimes};
use std::io::{self, Read, Seek, Write};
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
    if move_sources
        && overwrites.is_empty()
        && result.defer_move_conflicts(
            sources,
            destination,
            cancelled,
            windows_replace::transfer_version,
            windows_replace::merge_version,
        )
    {
        return Ok(result);
    }
    // Preserve native renames for local batches on a single fixed drive.
    let native = move_sources
        && overwrites.is_empty()
        && local_drive(destination).is_some_and(|drive| {
            sources
                .iter()
                .all(|source| local_drive(Path::new(source)) == Some(drive))
        });
    let mut pending = Vec::new();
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
        let outcome = (|| -> io::Result<()> {
            let mut target = copy_destination(path, destination, move_sources)?;
            if let Some(choice) = overwrites.iter().find(|item| item.source == *source) {
                target = choice.target(&target)?;
            }
            let _parent = hold_directory(
                path.parent()
                    .ok_or_else(|| io::Error::other("Expected a source folder"))?,
                cancelled,
            )?;
            let output = target.to_string_lossy().into_owned();
            let expected = windows_replace::transfer_version(&target)?;
            let mut merge = None;
            if let Some(token) = &expected {
                let Some(choice) = overwrites.iter().find(|choice| {
                    choice.rename.is_none()
                        && choice.source == *source
                        && choice.destination == output
                        && choice.expected == *token
                }) else {
                    result.conflicts.push(CopyConflict::inspect(
                        source,
                        &target,
                        token.clone(),
                        cancelled,
                        windows_replace::merge_version,
                    )?);
                    return Ok(());
                };
                if windows_replace::transfer_version(path)?.as_ref() == Some(token) {
                    return Err(io::Error::other("Cannot replace an entry with itself"));
                }
                if token.starts_with("tree:") {
                    if !fs::symlink_metadata(path)?.is_dir()
                        || path.canonicalize()?.starts_with(target.canonicalize()?)
                    {
                        return Err(io::Error::other(
                            "Cannot merge into the source or a parent of the source",
                        ));
                    }
                    merge = Some(choice.merge_choices()?);
                }
            }
            if native && expected.is_none() {
                let entry = open_entry(path, DELETE | FILE_READ_ATTRIBUTES)?;
                if cancelled.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                match rename_open_without_replace(&entry, &target) {
                    Ok(()) => {
                        result.moved_sources.push(source.clone());
                        result.completed.push(output);
                        result.changed_destinations.push(target);
                        return Ok(());
                    }
                    Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {}
                    Err(e) => return Err(e),
                }
            }
            let plan = move_sources
                .then(|| scan_for_move(path, cancelled))
                .transpose()?;
            if fs::symlink_metadata(path)?.is_dir() {
                if expected.is_some() && merge.is_none() {
                    return Err(io::Error::other("Cannot replace a file with a folder"));
                }
                let skipped = copy_folder(
                    path,
                    &target,
                    cancelled,
                    &mut report,
                    &mut result.changed_destinations,
                    merge.as_ref(),
                )?;
                if move_sources && skipped {
                    return Err(io::Error::other("Some merge conflicts were skipped. Copies were kept and move sources retained."));
                }
            } else {
                if let Err(error) =
                    publish_file(path, &target, expected.as_deref(), cancelled, &mut report)
                {
                    if error.kind() == io::ErrorKind::AlreadyExists {
                        if let Some(expected) = windows_replace::version(&target)? {
                            result.conflicts.push(CopyConflict {
                                merge: None,
                                rename: None,
                                incompatible: false,
                                source: source.clone(),
                                destination: output,
                                expected,
                            });
                            return Ok(());
                        }
                    }
                    return Err(error);
                }
                result.changed_destinations.push(target.clone());
            }
            if let Some(plan) = plan {
                pending.push((source.clone(), target, plan));
            }
            result.completed.push(output);
            Ok(())
        })();
        if let Err(error) = outcome {
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            result.failures.push(CopyFailure {
                source: source.clone(),
                message: error.to_string(),
            });
        }
        progress(index + 1, bytes);
    }
    if !pending.is_empty() {
        if !cancelled.load(Ordering::Acquire)
            && pending.len() + result.moved_sources.len() == sources.len()
        {
            for (source, _, plan) in &pending {
                if let Err(error) = plan.verify_destination(destination, cancelled) {
                    if !cancelled.load(Ordering::Acquire) {
                        result.failures.push(CopyFailure {
                            source: source.clone(),
                            message: error.to_string(),
                        });
                    }
                    break;
                }
            }
        }
        if pending.len() + result.moved_sources.len() == sources.len()
            && result.failures.is_empty()
            && !cancelled.load(Ordering::Acquire)
        {
            for (source, target, plan) in pending {
                if cancelled.load(Ordering::Acquire) {
                    break;
                }
                match finish_move(plan, Path::new(&source), &target, cancelled)? {
                    None => result.moved_sources.push(source),
                    Some(message) => {
                        result.review_sources.push(source.clone());
                        result.failures.push(CopyFailure { source, message });
                        break;
                    }
                }
            }
        } else {
            result.recovery.push(
                "Move incomplete. Sources for the copied items were kept. Check both locations before retrying."
                    .into(),
            );
        }
    }
    result.cancelled = cancelled.load(Ordering::Acquire);
    Ok(result)
}

fn local_drive(path: &Path) -> Option<u8> {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    let root = [letter as u16, ':' as u16, b'\\' as u16, 0];
    const DRIVE_FIXED: u32 = 3;
    (unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_FIXED).then_some(letter)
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
    changed: &mut Vec<PathBuf>,
    merge: Option<&crate::copy_result::MergeChoices>,
) -> io::Result<bool> {
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    if destination
        .canonicalize()?
        .starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other("A folder cannot be copied into itself"));
    }
    if merge.is_none() {
        fs::create_dir(target)?;
    }
    changed.push(target.to_owned());
    let mut state = FolderCopy {
        root: target,
        merge,
        remaining: 100_000,
        skipped: false,
        cancelled,
        written: &mut written,
    };
    state.copy_contents(source, target, 0)?;
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(state.skipped)
}

struct FolderCopy<'a> {
    root: &'a Path,
    merge: Option<&'a crate::copy_result::MergeChoices>,
    remaining: usize,
    skipped: bool,
    cancelled: &'a AtomicBool,
    written: &'a mut dyn FnMut(u64),
}

impl FolderCopy<'_> {
    fn copy_contents(&mut self, source: &Path, destination: &Path, depth: usize) -> io::Result<()> {
        if depth >= 128 {
            return Err(io::Error::other("Folder copy exceeds the depth limit"));
        }
        let output = open_entry(destination, FILE_READ_ATTRIBUTES)?;
        if !output.metadata()?.is_dir()
            || output.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(io::Error::other("Destination folder changed during copy"));
        }
        let directory = open_entry(source, FILE_READ_ATTRIBUTES)?;
        let metadata = directory.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("Expected a folder outside reparse points"));
        }
        for child in fs::read_dir(source)? {
            if self.cancelled.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| io::Error::other("Folder copy exceeds the entry limit"))?;
            let child = child?;
            let name = child.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| io::Error::other("Unsupported entry name"))?;
            crate::validate_entry_name(name).map_err(io::Error::other)?;
            let target = destination.join(name);
            let directory = child.file_type()?.is_dir();
            let mut expected = None;
            let mut existing_folder = false;
            if let Some(choices) = self.merge {
                let relative = target.strip_prefix(self.root).map_err(io::Error::other)?;
                let token = windows_replace::transfer_version(&target)?;
                if let Some((approved, replace)) = choices.get(relative) {
                    if token.as_ref() != Some(approved) {
                        return Err(io::Error::other("Destination changed during merge"));
                    }
                    if !replace {
                        self.skipped = true;
                        continue;
                    }
                    if directory || approved.starts_with("tree:") {
                        return Err(io::Error::other("Incompatible folder merge choice"));
                    }
                    expected = Some(approved.as_str());
                } else if let Some(token) = token {
                    if !directory || !token.starts_with("tree:") {
                        return Err(io::Error::other(
                            "New conflict during merge. Review the folder again.",
                        ));
                    }
                    existing_folder = true;
                }
            }
            if directory {
                if !existing_folder {
                    fs::create_dir(&target)?;
                }
                self.copy_contents(&child.path(), &target, depth + 1)?;
            } else {
                publish_file(
                    &child.path(),
                    &target,
                    expected,
                    self.cancelled,
                    &mut *self.written,
                )?;
            }
        }
        Ok(())
    }
}

// The caller holds the source and destination directories until publication.
pub(crate) fn copy_file(
    source: &Path,
    target: &Path,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<()> {
    publish_file(source, target, None, cancelled, &mut written)
}

fn publish_file(
    source: &Path,
    target: &Path,
    expected: Option<&str>,
    cancelled: &AtomicBool,
    mut written: impl FnMut(u64),
) -> io::Result<()> {
    let mut file = open_entry(source, FILE_GENERIC_READ)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Windows copy supports regular files"));
    }
    let destination = target
        .parent()
        .ok_or_else(|| io::Error::other("Expected a destination folder"))?;
    crate::common::devices::check_write_space(destination, metadata.len())?;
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
    file.rewind()?;
    staged.as_file_mut().rewind()?;
    if file.metadata()?.len() != metadata.len()
        || staged.as_file().metadata()?.len() != metadata.len()
    {
        return Err(io::Error::other("Copy size changed during transfer"));
    }
    crate::delete_worker::compare_bytes(&file, staged.as_file(), metadata.len(), cancelled)?;
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if let Some(token) = expected {
        if windows_replace::version(target)?.as_deref() != Some(token) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Destination changed during copy",
            ));
        }
        staged.persist(target).map_err(|error| error.error)?;
    } else {
        staged
            .persist_noclobber(target)
            .map_err(|error| error.error)?;
    }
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

        let interrupted = run(
            &sources,
            destination.path(),
            &[],
            true,
            &cancelled,
            |count, _| {
                if count == 1 {
                    cancelled.store(true, Ordering::Release);
                }
            },
        )?;
        assert!(interrupted.cancelled);
        assert_eq!(fs::read(source.join(relative))?, bytes);
        fs::remove_dir_all(&target)?;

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
    fn verifies_every_destination_before_removing_any_source() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("out");
        fs::create_dir(&destination)?;
        let sources =
            ["first", "second"].map(|name| root.path().join(name).to_string_lossy().into_owned());
        fs::write(&sources[0], b"first")?;
        fs::write(&sources[1], b"second")?;
        fs::write(destination.join("second"), b"old")?;
        let flag = AtomicBool::new(false);
        let review = run(&sources, &destination, &[], true, &flag, |_, _| {})?;
        assert_eq!(review.deferred_sources, [sources[0].clone()]);
        assert!(!destination.join("first").exists());
        let failed = run(
            &sources,
            &destination,
            &review.conflicts,
            true,
            &flag,
            |count, _| {
                if count == 2 {
                    fs::write(destination.join("first"), b"other").unwrap();
                }
            },
        )?;
        assert_eq!(failed.failures.len(), 1);
        assert!(failed.moved_sources.is_empty());
        assert_eq!(fs::read(&sources[0])?, b"first");
        assert_eq!(fs::read(&sources[1])?, b"second");
        let review = run(&sources, &destination, &[], true, &flag, |_, _| {})?;
        let moved = run(
            &sources,
            &destination,
            &review.conflicts,
            true,
            &flag,
            |_, _| {},
        )?;
        assert_eq!(moved.moved_sources, sources);
        assert_eq!(fs::read_dir(&destination)?.count(), 2);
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
        let plan = scan_for_move(&source, &cancelled)?;
        copy_folder(&source, &target, &cancelled, |_| {}, &mut Vec::new(), None)?;
        plan.verify_destination(&destination, &cancelled)?;
        assert_eq!(finish_move(plan, &source, &target, &cancelled)?, None);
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
        let plan = scan_for_move(&source, &cancelled)?;
        copy_file(&source, &target, &cancelled, |_| {})?;
        assert!(plan.verify_destination(&destination, &cancelled).is_err());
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
        assert_eq!(collision.conflicts.len(), 1);
        let mut choices = collision.conflicts;
        assert_eq!(choices[0].merge.as_ref().unwrap().len(), 1);
        fs::write(nested.join("Report.txt"), b"incoming")?;
        fs::write(nested.join("New.txt"), b"new")?;
        fs::write(destination.join("Source/Nested/Only.txt"), b"only")?;
        let kept = run(
            &sources,
            &destination,
            &choices,
            false,
            &cancelled,
            |_, _| {},
        )?;
        assert_eq!(kept.completed.len(), 1);
        assert_eq!(
            fs::read(destination.join("Source/Nested/Report.txt"))?,
            b"report"
        );
        assert_eq!(fs::read(destination.join("Source/Nested/New.txt"))?, b"new");
        choices = run(&sources, &destination, &[], false, &cancelled, |_, _| {})?.conflicts;
        for item in choices[0].merge.as_mut().unwrap() {
            item.replace = true;
        }
        let merged = run(
            &sources,
            &destination,
            &choices,
            false,
            &cancelled,
            |_, _| {},
        )?;
        assert_eq!(merged.completed.len(), 1);
        assert_eq!(
            fs::read(destination.join("Source/Nested/Report.txt"))?,
            b"incoming"
        );
        assert_eq!(
            fs::read(destination.join("Source/Nested/Only.txt"))?,
            b"only"
        );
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
