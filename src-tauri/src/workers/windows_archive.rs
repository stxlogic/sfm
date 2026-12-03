use crate::windows_paths::{hold_directory, open_entry};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TEMPORARY,
    FILE_GENERIC_READ, FILE_READ_ATTRIBUTES,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 128;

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
        let _parent = hold_directory(path.parent().unwrap(), cancelled)?;
        add_entries(path, name, 0, &mut entries, cancelled)?;
    }

    // Create the staging file after collecting input names, including when the
    // chosen destination is inside a selected folder.
    let mut staged = tempfile::Builder::new()
        .prefix(".sfm-zip-")
        .make_in(destination, |path| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .attributes(FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_TEMPORARY)
                .open(path)
        })?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
