use crate::windows_paths::{hold_directory, move_without_replace, open_entry, staged_file};
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

#[path = "windows_archive_formats.rs"]
mod formats;
pub use formats::{compress_tar, extract_other};

pub fn compress_with_recovery(
    sources: &[String],
    destination: &Path,
    format: &str,
    overwrites: &[crate::copy_result::CopyConflict],
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64, u64, usize),
) -> io::Result<crate::copy_result::CopyResult> {
    use crate::copy_result::{CopyConflict, CopyResult};
    use crate::windows_replace;

    let _destination = hold_directory(destination, cancelled)?;
    let mut result = CopyResult::default();
    windows_replace::recover(destination, cancelled, &mut result)?;
    let first = sources
        .first()
        .ok_or_else(|| io::Error::other("Select an archive input"))?;
    let stem = Path::new(first)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| io::Error::other("Invalid archive name"))?;
    let suffix = match format {
        "compress-tar-gz" => "tar.gz",
        "compress-tar-xz" => "tar.xz",
        _ => "zip",
    };
    let name = format!("{stem}.{suffix}");
    crate::validate_entry_name(&name).map_err(io::Error::other)?;
    let target = destination.join(name);
    let output = target.to_string_lossy().into_owned();
    let mut build = |folder: &Path| match format {
        "compress-tar-gz" | "compress-tar-xz" => compress_tar(
            sources,
            folder,
            format == "compress-tar-xz",
            cancelled,
            &mut progress,
        ),
        _ => compress(sources, folder, cancelled, &mut progress),
    };
    if let Some(expected) = windows_replace::version(&target)? {
        if !overwrites.iter().any(|choice| {
            choice.source == *first && choice.destination == output && choice.expected == expected
        }) {
            result.conflicts.push(CopyConflict {
                merge: None,
                rename: None,
                incompatible: false,
                source: first.clone(),
                destination: output,
                expected,
            });
            return Ok(result);
        }
        let stage_parent = destination.canonicalize()?;
        for path in sources {
            let source = Path::new(path);
            if windows_replace::version(source)?.as_deref() == Some(&expected) {
                return Err(io::Error::other("The archive destination is also an input"));
            }
            if fs::symlink_metadata(source)?.is_dir()
                && stage_parent.starts_with(source.canonicalize()?)
            {
                return Err(io::Error::other(
                    "Choose an archive destination outside the selected folder when overwriting",
                ));
            }
        }
        let overwrite =
            windows_replace::publish_archive(&target, &expected, cancelled, |incoming| {
                let staged = tempfile::Builder::new()
                    .prefix(".sfm-archive-")
                    .tempdir_in(incoming.parent().unwrap())?;
                move_without_replace(&build(staged.path())?, incoming)
            });
        if let Err(error) = overwrite {
            if error.kind() == io::ErrorKind::AlreadyExists {
                if let Some(expected) = windows_replace::version(&target)? {
                    result.conflicts.push(CopyConflict {
                        merge: None,
                        rename: None,
                        incompatible: false,
                        source: first.clone(),
                        destination: output,
                        expected,
                    });
                    return Ok(result);
                }
            }
            return Err(error);
        }
    } else {
        build(destination)?;
    }
    result.completed.push(output);
    result.changed_destinations.push(target);
    Ok(result)
}

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 128;
const MAX_EXTRACTED_BYTES: u64 = 16 * 1024 * 1024 * 1024;

struct ArchiveEntry {
    path: PathBuf,
    name: String,
    directory: bool,
    bytes: u64,
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn entry_name(path: &Path) -> io::Result<&str> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("Invalid archive entry name"))?;
    crate::validate_entry_name(name).map_err(io::Error::other)?;
    Ok(name)
}

pub(super) fn unique_extraction_target(destination: &Path, stem: &str) -> io::Result<PathBuf> {
    for index in 0..100_000 {
        let name = if index == 0 {
            stem.to_owned()
        } else {
            format!("{stem} ({index})")
        };
        crate::validate_entry_name(&name).map_err(io::Error::other)?;
        let target = destination.join(name);
        match fs::symlink_metadata(&target) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(target),
            Ok(_) => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("No available extraction folder name"))
}

fn add_entries(
    path: PathBuf,
    name: String,
    depth: usize,
    entries: &mut Vec<ArchiveEntry>,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    check_cancelled(cancelled)?;
    if entries.len() >= MAX_ENTRIES || depth > MAX_DEPTH {
        return Err(io::Error::other(
            "Archive selection exceeds the entry or depth limit",
        ));
    }
    let handle = open_entry(&path, FILE_READ_ATTRIBUTES)?;
    let metadata = handle.metadata()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(format!(
            "Cannot archive a reparse point: {}",
            path.display()
        )));
    }
    entries.push(ArchiveEntry {
        path: path.clone(),
        name: name.clone(),
        directory: metadata.is_dir(),
        bytes: if metadata.is_dir() { 0 } else { metadata.len() },
    });
    if metadata.is_dir() {
        for child in fs::read_dir(path)? {
            let child = child?.path();
            let child_name = format!("{name}/{}", entry_name(&child)?);
            add_entries(child, child_name, depth + 1, entries, cancelled)?;
        }
    }
    Ok(())
}

fn collect_entries(sources: &[String], cancelled: &AtomicBool) -> io::Result<Vec<ArchiveEntry>> {
    let mut entries = Vec::new();
    let mut names = HashSet::new();
    for source in sources {
        let path = PathBuf::from(source);
        let name = entry_name(&path)?.to_owned();
        if !names.insert(name.to_lowercase()) {
            return Err(io::Error::other(
                "Selected entries have the same archive name",
            ));
        }
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Expected a source folder"))?;
        let _parent = hold_directory(parent, cancelled)?;
        add_entries(path, name, 0, &mut entries, cancelled)?;
    }
    Ok(entries)
}

pub fn compress(
    sources: &[String],
    destination: &Path,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64, u64, usize),
) -> io::Result<PathBuf> {
    let _destination = hold_directory(destination, cancelled)?;
    let first = sources
        .first()
        .ok_or_else(|| io::Error::other("Select an archive input"))?;
    let stem = Path::new(first)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| io::Error::other("Invalid archive name"))?;
    let target_name = format!("{stem}.zip");
    crate::validate_entry_name(&target_name).map_err(io::Error::other)?;
    let target = destination.join(target_name);
    match fs::symlink_metadata(&target) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "The ZIP destination already exists",
            ))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let entries = collect_entries(sources, cancelled)?;

    // Create the staging file after collecting input names, including when the
    // chosen destination is inside a selected folder.
    let mut staged = staged_file(destination, ".sfm-zip-")?;
    let mut writer = ZipWriter::new(staged.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut buffer = vec![0; 128 * 1024];
    let mut bytes = 0u64;
    let mut last_update = Instant::now();
    let total_bytes = entries
        .iter()
        .map(|entry| entry.bytes)
        .fold(0u64, u64::saturating_add);
    progress(0, 0, total_bytes, entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let _parent = hold_directory(entry.path.parent().unwrap(), cancelled)?;
        let file = open_entry(&entry.path, FILE_GENERIC_READ)?;
        let metadata = file.metadata()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || metadata.is_dir() != entry.directory
        {
            return Err(io::Error::other(format!(
                "Archive input changed: {}",
                entry.path.display()
            )));
        }
        if entry.directory {
            writer.add_directory(&entry.name, options)?;
        } else {
            writer.start_file(
                &entry.name,
                options.large_file(metadata.len() >= u32::MAX as u64 - 16 * 1024 * 1024),
            )?;
            let mut file = file;
            loop {
                check_cancelled(cancelled)?;
                let length = file.read(&mut buffer)?;
                if length == 0 {
                    break;
                }
                writer.write_all(&buffer[..length])?;
                bytes = bytes.saturating_add(length as u64);
                if last_update.elapsed().as_millis() >= 100 {
                    progress(index, bytes, total_bytes, entries.len());
                    last_update = Instant::now();
                }
            }
        }
        if last_update.elapsed().as_millis() >= 100 || index + 1 == entries.len() {
            progress(index + 1, bytes, total_bytes, entries.len());
            last_update = Instant::now();
        }
    }
    writer.finish()?.sync_all()?;
    check_cancelled(cancelled)?;
    staged
        .persist_noclobber(&target)
        .map_err(|error| error.error)?;
    Ok(target)
}

pub fn extract(
    source: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64, u64, usize),
) -> io::Result<PathBuf> {
    let name = entry_name(source)?;
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    if !source
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        return Err(io::Error::other("Windows extraction supports ZIP files"));
    }
    crate::validate_entry_name(stem).map_err(io::Error::other)?;
    let _destination = hold_directory(destination, cancelled)?;
    let target = unique_extraction_target(destination, stem)?;
    let _parent = hold_directory(source.parent().unwrap(), cancelled)?;
    let file = open_entry(source, FILE_GENERIC_READ)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other(format!("Not a regular ZIP file: {name}")));
    }
    let mut archive = ZipArchive::new(file)?;
    let total_entries = archive.len();
    if total_entries > MAX_ENTRIES {
        return Err(io::Error::other("ZIP exceeds the entry limit"));
    }
    let total = archive
        .decompressed_size()
        .and_then(|bytes| u64::try_from(bytes).ok())
        .filter(|bytes| *bytes <= MAX_EXTRACTED_BYTES)
        .ok_or_else(|| io::Error::other("ZIP exceeds the expanded size limit"))?;
    let staging = tempfile::Builder::new()
        .prefix(".sfm-zip-")
        .tempdir_in(destination)?;
    let mut names = HashSet::new();
    let mut buffer = vec![0; 128 * 1024];
    let mut written = 0;
    let mut last_update = Instant::now();
    progress(0, 0, total, total_entries);
    for index in 0..total_entries {
        check_cancelled(cancelled)?;
        let mut entry = archive.by_index(index)?;
        let directory = entry.is_dir();
        let name = entry.name()?;
        let name = name.trim_end_matches('/');
        if entry.is_symlink() || !names.insert(name.to_lowercase()) {
            return Err(io::Error::other("ZIP contains a link or duplicate entry"));
        }
        let mut target = staging.path().to_owned();
        for (depth, component) in name.split('/').enumerate() {
            if depth >= MAX_DEPTH {
                return Err(io::Error::other("ZIP exceeds the depth limit"));
            }
            crate::validate_entry_name(component).map_err(io::Error::other)?;
            target.push(component);
        }
        if directory {
            fs::create_dir_all(&target)?;
        } else {
            fs::create_dir_all(target.parent().unwrap())?;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)?;
            loop {
                check_cancelled(cancelled)?;
                let count = entry.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                written += count as u64;
                if written > total {
                    return Err(io::Error::other("ZIP exceeded its declared size"));
                }
                file.write_all(&buffer[..count])?;
                if last_update.elapsed().as_millis() >= 100 {
                    progress(index, written, total, total_entries);
                    last_update = Instant::now();
                }
            }
            file.sync_all()?;
        }
    }
    check_cancelled(cancelled)?;
    move_without_replace(staging.path(), &target)?;
    let _ = staging.keep();
    progress(total_entries, written, total, total_entries);
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_a_zip_and_rejects_parent_paths_without_publication() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("Valid"))?;
        fs::write(root.path().join("Valid/keep.txt"), b"keep")?;
        fs::write(root.path().join("Valid (1)"), b"keep")?;
        let cancelled = AtomicBool::new(false);
        for (name, archive_path) in [("Valid", "Folder/Report.txt"), ("Invalid", "../Escape.txt")] {
            let path = root.path().join(format!("{name}.zip"));
            let mut writer = ZipWriter::new(fs::File::create(&path)?);
            writer.start_file(archive_path, SimpleFileOptions::default())?;
            writer.write_all(b"report")?;
            writer.finish()?;
            let result = extract(&path, root.path(), &cancelled, |_, _, _, _| {});
            if name == "Valid" {
                let extracted = result?;
                assert_eq!(extracted, root.path().join("Valid (2)"));
                assert_eq!(fs::read(extracted.join("Folder/Report.txt"))?, b"report");
                assert_eq!(fs::read(root.path().join("Valid/keep.txt"))?, b"keep");
                assert_eq!(fs::read(root.path().join("Valid (1)"))?, b"keep");
            } else {
                assert!(result.is_err());
                assert!(!root.path().join(name).exists());
                assert!(!root.path().join("Escape.txt").exists());
            }
        }
        assert_eq!(fs::read_dir(root.path())?.count(), 5);
        Ok(())
    }

    #[test]
    fn compresses_folder_contents_and_keeps_existing_archives() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Reports");
        fs::create_dir(&folder)?;
        fs::create_dir(folder.join("Empty"))?;
        fs::write(folder.join("notes.txt"), b"report contents")?;
        let sources = [folder.to_string_lossy().into_owned()];
        let cancelled = AtomicBool::new(false);
        let target = compress(&sources, root.path(), &cancelled, |_, _, _, _| {})?;
        let original = fs::read(&target)?;
        let mut archive = zip::ZipArchive::new(io::Cursor::new(&original))?;
        assert!(archive.by_name("Reports/Empty/")?.is_dir());
        let mut contents = String::new();
        archive
            .by_name("Reports/notes.txt")?
            .read_to_string(&mut contents)?;
        assert_eq!(contents, "report contents");

        let error = compress(&sources, root.path(), &cancelled, |_, _, _, _| {}).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&target)?, original);
        assert_eq!(fs::read(folder.join("notes.txt"))?, b"report contents");
        Ok(())
    }

    #[test]
    fn preserves_an_archive_created_during_compression() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("notes.txt");
        let target = root.path().join("notes.zip");
        fs::write(&source, b"report contents")?;
        let error = compress(
            &[source.to_string_lossy().into_owned()],
            root.path(),
            &AtomicBool::new(false),
            |count, _, _, _| {
                if count == 0 {
                    fs::write(&target, b"other archive").unwrap();
                }
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(target)?, b"other archive");
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn cancelled_compression_cleans_up_staging_file() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("notes.txt");
        fs::write(&source, b"report contents")?;
        let cancelled = AtomicBool::new(false);
        let error = compress(
            &[source.to_string_lossy().into_owned()],
            root.path(),
            &cancelled,
            |_, _, _, _| cancelled.store(true, Ordering::Release),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(root.path())?.count(), 1);
        assert_eq!(fs::read(source)?, b"report contents");
        Ok(())
    }
}
