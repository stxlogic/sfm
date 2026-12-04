use super::copy_worker::{self, CopyConflict, CopyResult};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
mod native;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArchiveMode {
    Compress,
    CompressTarGz,
    CompressTarXz,
    Extract,
}

#[derive(Clone, Copy)]
enum Format {
    Zip,
    Tar,
    SevenZip,
    Raw,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    None,
    Gzip,
    Xz,
    Bzip2,
}

const SUFFIXES: &[(&str, Format, Filter)] = &[
    (".tar.gz", Format::Tar, Filter::Gzip),
    (".tar.xz", Format::Tar, Filter::Xz),
    (".tar.bz2", Format::Tar, Filter::Bzip2),
    (".tgz", Format::Tar, Filter::Gzip),
    (".zip", Format::Zip, Filter::None),
    (".tar", Format::Tar, Filter::None),
    (".7z", Format::SevenZip, Filter::None),
    (".gz", Format::Raw, Filter::Gzip),
    (".xz", Format::Raw, Filter::Xz),
    (".bz2", Format::Raw, Filter::Bzip2),
];

fn extraction(name: &str) -> Result<(&str, Format, Filter), String> {
    let lower = name.to_ascii_lowercase();
    SUFFIXES
        .iter()
        .find_map(|&(suffix, format, filter)| {
            lower
                .strip_suffix(suffix)
                .map(|stem| (&name[..stem.len()], format, filter))
        })
        .filter(|(stem, _, _)| !stem.is_empty())
        .ok_or_else(|| "Unsupported archive filename".into())
}

fn canonical_input(source: &Path) -> Result<PathBuf, String> {
    let name = source.file_name().ok_or("Invalid archive source")?;
    let parent = source.parent().ok_or("Invalid archive source")?;
    Ok(parent
        .canonicalize()
        .map_err(|error| error.to_string())?
        .join(name))
}

pub fn destination(
    mode: ArchiveMode,
    sources: &[String],
    directory: &Path,
) -> Result<PathBuf, String> {
    let first = Path::new(sources.first().ok_or("Select an archive input")?);
    let filename = first
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid archive name")?;
    let stem = first
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("Invalid archive name")?;
    let name = match mode {
        ArchiveMode::Compress => format!("{stem}.zip"),
        ArchiveMode::CompressTarGz => format!("{stem}.tar.gz"),
        ArchiveMode::CompressTarXz => format!("{stem}.tar.xz"),
        ArchiveMode::Extract if sources.len() == 1 => extraction(filename)?.0.to_owned(),
        ArchiveMode::Extract => return Err("Select one archive per extraction job".into()),
    };
    crate::validate_entry_name(&name)?;
    let target = directory.join(name);
    let existing = fs::symlink_metadata(&target).ok();
    for source in sources {
        let actual = canonical_input(Path::new(source))?;
        if matches!(mode, ArchiveMode::Extract) && actual.parent() != Some(directory) {
            return Err("Extract beside the archive".into());
        }
        if actual
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b".efm-copy-")
        {
            return Err("Copy recovery folders cannot be archived directly".into());
        }
        let metadata = fs::symlink_metadata(&actual).map_err(|e| e.to_string())?;
        if metadata.is_dir() && directory.starts_with(&actual) {
            return Err("The archive destination is inside a selected folder".into());
        }
        if actual == target
            || existing
                .as_ref()
                .is_some_and(|old| old.dev() == metadata.dev() && old.ino() == metadata.ino())
        {
            return Err("An archive source and destination are the same entry".into());
        }
    }
    Ok(target)
}

struct Workspace {
    path: PathBuf,
    directory: File,
    _active: copy_worker::ActiveWorkspace,
}

impl Workspace {
    fn new(parent: &Path) -> io::Result<Self> {
        let (path, active) = copy_worker::create_workspace(parent)?;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&path)?;
        Ok(Self {
            path,
            directory,
            _active: active,
        })
    }

    fn is_current(&self) -> bool {
        match (fs::symlink_metadata(&self.path), self.directory.metadata()) {
            (Ok(path), Ok(open)) => path.dev() == open.dev() && path.ino() == open.ino(),
            _ => false,
        }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.is_current() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

pub fn run(
    mode: ArchiveMode,
    sources: &[String],
    directory: &Path,
    target: &Path,
    overwrites: &[CopyConflict],
    flag: &AtomicBool,
    progress: impl FnMut([u64; 4]),
) -> Result<CopyResult, String> {
    let original = &sources[0];
    // Pin the output selected while the operation held its path reservation.
    if destination(mode, sources, directory)? != target {
        return Err("Archive destination changed".into());
    }
    let expected = match fs::symlink_metadata(target) {
        Ok(_) => Some(copy_worker::version(target).map_err(|e| e.to_string())?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
    if let Some(choice) = overwrites.first() {
        if Path::new(&choice.destination) != target || Some(&choice.expected) != expected.as_ref() {
            return Err("Archive destination changed since the conflict was shown".into());
        }
    } else if let Some(expected) = expected {
        return Ok(CopyResult {
            conflicts: vec![CopyConflict {
                source: original.clone(),
                destination: target.to_string_lossy().into_owned(),
                expected,
            }],
            ..Default::default()
        });
    }
    let workspace = Workspace::new(directory).map_err(|e| e.to_string())?;
    crate::common::devices::check_write_space(&workspace.directory, 1)
        .map_err(|error| error.to_string())?;
    let name = target.file_name().ok_or("Invalid Archive destination")?;
    let output = workspace.path.join(name);
    let staged = output
        .to_str()
        .ok_or("Unsupported archive output path")?
        .to_owned();
    let canonical_sources = sources
        .iter()
        .map(|source| {
            canonical_input(Path::new(source))?
                .into_os_string()
                .into_string()
                .map_err(|_| "Unsupported archive source path".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let _locale = native::Utf8Locale::enter()?;
    let anchored_output = fd_path(&workspace.directory).join(name);
    let mut meter = Meter::new(flag, progress);
    match mode {
        ArchiveMode::Extract => {
            let source = Path::new(&canonical_sources[0]);
            let (_, format, filter) = extraction(source.file_name().unwrap().to_str().unwrap())?;
            unpack(source, &anchored_output, format, filter, &mut meter)?;
        }
        _ => pack(mode, &canonical_sources, &anchored_output, &mut meter)?,
    }
    meter.check()?;
    if !workspace.is_current() {
        return Err("Archive workspace changed before commit".into());
    }
    let choices: Vec<_> = overwrites
        .iter()
        .cloned()
        .map(|mut choice| {
            choice.source = staged.clone();
            choice
        })
        .collect();
    let mut result = copy_worker::transfer_with_progress(
        &[staged],
        directory,
        Some(&[target.to_owned()]),
        &choices,
        false,
        flag,
        |_| {},
    );
    for conflict in &mut result.conflicts {
        conflict.source.clone_from(original);
    }
    Ok(result)
}

const MAX_ENTRIES: usize = 100_000;
const MAX_BYTES: u64 = 16 * 1024 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const BLOCK: usize = 64 * 1024;

fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn open_input(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn output_file(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|error| error.to_string())
}

struct Meter<'a, F> {
    flag: &'a AtomicBool,
    progress: F,
    total: u64,
    total_entries: u64,
    entries: u64,
    last: Option<std::time::Instant>,
}

impl<'a, F: FnMut([u64; 4])> Meter<'a, F> {
    fn new(flag: &'a AtomicBool, progress: F) -> Self {
        Self {
            flag,
            progress,
            total: 0,
            total_entries: 0,
            entries: 0,
            last: None,
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.flag.load(Ordering::Acquire) {
            Err("Archive operation cancelled".into())
        } else {
            Ok(())
        }
    }

    fn report(&mut self, bytes: u64, force: bool) {
        if force
            || self
                .last
                .is_none_or(|last| last.elapsed().as_millis() >= 100)
        {
            (self.progress)([
                self.entries,
                bytes.min(self.total),
                self.total,
                self.total_entries,
            ]);
            self.last = Some(std::time::Instant::now());
        }
    }
}

fn safe_name(name: &str) -> Result<&str, String> {
    let name = name.strip_suffix('/').unwrap_or(name);
    if name.contains(['\\', ':'])
        || name.split('/').count() > MAX_DEPTH
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(format!("Unsafe archive path {name:?}"));
    }
    Ok(name)
}

fn visit(
    path: &Path,
    name: &str,
    flag: &AtomicBool,
    apply: &mut impl FnMut(&str, &mut File, &fs::Metadata) -> Result<(), String>,
) -> Result<(), String> {
    if flag.load(Ordering::Acquire) {
        return Err("Archive operation cancelled".into());
    }
    safe_name(name)?;
    let mut file = open_input(path)?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(format!("Unsupported archive input {name:?}"));
    }
    apply(name, &mut file, &metadata)?;
    if metadata.is_dir() {
        for child in fs::read_dir(fd_path(&file)).map_err(|e| e.to_string())? {
            let child = child.map_err(|e| e.to_string())?;
            let filename = child.file_name();
            if filename.as_bytes().starts_with(b".efm-copy-") {
                return Err("Copy recovery folders cannot be archived".into());
            }
            let child_name = filename
                .to_str()
                .ok_or("Archive input name is unavailable as UTF-8")?;
            visit(&child.path(), &format!("{name}/{child_name}"), flag, apply)?;
        }
    }
    Ok(())
}

fn pack(
    mode: ArchiveMode,
    sources: &[String],
    target: &Path,
    meter: &mut Meter<'_, impl FnMut([u64; 4])>,
) -> Result<(), String> {
    let (format, filter) = match mode {
        ArchiveMode::Compress => (Format::Zip, Filter::None),
        ArchiveMode::CompressTarGz => (Format::Tar, Filter::Gzip),
        ArchiveMode::CompressTarXz => (Format::Tar, Filter::Xz),
        ArchiveMode::Extract => unreachable!(),
    };
    let mut entries = std::collections::HashMap::new();
    let mut scan = |name: &str, _: &mut File, metadata: &fs::Metadata| {
        let size = if metadata.is_file() {
            metadata.len()
        } else {
            0
        };
        meter.total = meter
            .total
            .checked_add(size)
            .ok_or("Archive byte limit exceeded")?;
        if entries.len() >= MAX_ENTRIES || meter.total > MAX_BYTES {
            return Err("Archive size or entry limit exceeded".into());
        }
        let identity = (
            metadata.dev(),
            metadata.ino(),
            metadata.mode(),
            size,
            metadata.mtime(),
            metadata.mtime_nsec(),
        );
        if entries.insert(name.to_owned(), identity).is_some() {
            return Err(format!("Duplicate archive input {name:?}"));
        }
        Ok(())
    };
    let flag = meter.flag;
    for source in sources {
        let path = Path::new(source);
        visit(
            path,
            path.file_name().unwrap().to_str().unwrap(),
            flag,
            &mut scan,
        )?;
    }
    meter.total_entries = entries.len() as u64;
    meter.report(0, true);
    let output = output_file(target)?;
    let mut writer = native::Handle::writer(output.as_raw_fd(), format, filter)?;
    let mut buffer = [0; BLOCK];
    let mut bytes = 0;
    let mut write = |name: &str, file: &mut File, metadata: &fs::Metadata| {
        let size = if metadata.is_file() {
            metadata.len()
        } else {
            0
        };
        let identity = (
            metadata.dev(),
            metadata.ino(),
            metadata.mode(),
            size,
            metadata.mtime(),
            metadata.mtime_nsec(),
        );
        if entries.remove(name) != Some(identity) {
            return Err(format!("Archive input changed: {name}"));
        }
        writer.header(name, metadata.mode() & 0o170777, size, metadata.mtime())?;
        if metadata.is_file() {
            let mut remaining = size;
            while remaining > 0 {
                meter.check()?;
                let limit = remaining.min(BLOCK as u64) as usize;
                let count = file.read(&mut buffer[..limit]).map_err(|e| e.to_string())?;
                if count == 0 {
                    return Err(format!("Archive input shrank: {name}"));
                }
                writer.write(&buffer[..count])?;
                remaining -= count as u64;
                bytes += count as u64;
                meter.report(bytes, false);
            }
            let after = file.metadata().map_err(|e| e.to_string())?;
            if (after.len(), after.mtime(), after.mtime_nsec())
                != (size, metadata.mtime(), metadata.mtime_nsec())
            {
                return Err(format!("Archive input changed: {name}"));
            }
        }
        writer.finish_entry()?;
        meter.entries += 1;
        meter.report(bytes, false);
        Ok(())
    };
    for source in sources {
        let path = Path::new(source);
        visit(
            path,
            path.file_name().unwrap().to_str().unwrap(),
            flag,
            &mut write,
        )?;
    }
    if !entries.is_empty() {
        return Err("Archive inputs changed during compression".into());
    }
    meter.check()?;
    writer.close()?;
    meter.report(bytes, true);
    Ok(())
}

fn unpack(
    source: &Path,
    target: &Path,
    format: Format,
    filter: Filter,
    meter: &mut Meter<'_, impl FnMut([u64; 4])>,
) -> Result<(), String> {
    use std::collections::{hash_map::Entry, HashMap};
    meter.check()?;
    let mut input = open_input(source)?;
    let metadata = input.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("Expected a regular archive file".into());
    }
    let mut reader = native::Handle::reader(input.as_raw_fd(), format, filter)?;
    meter.total = metadata.len();
    meter.report(0, true);
    let raw = matches!(format, Format::Raw);
    fs::create_dir(target).map_err(|e| e.to_string())?;
    let directory = File::open(target).map_err(|e| e.to_string())?;
    let mut raw_file = if raw {
        let name = target.file_name().ok_or("Missing extraction folder name")?;
        Some(output_file(&target.join(name))?)
    } else {
        None
    };
    let mut paths = HashMap::new();
    let mut root_seen = false;
    let mut bytes = 0u64;
    let mut buffer = [0; BLOCK];
    loop {
        meter.check()?;
        let Some(native::Member { name, kind, size }) = reader.next()? else {
            break;
        };
        if kind == libc::S_IFDIR && size.unwrap_or(0) != 0 {
            return Err("Archive directory contains data".into());
        }
        if size.is_some_and(|size| size > MAX_BYTES - bytes) {
            return Err("Archive expanded size limit exceeded".into());
        }
        if kind == libc::S_IFREG {
            if let Some(size) = size {
                crate::common::devices::check_write_space(&directory, size)
                    .map_err(|error| error.to_string())?;
            }
        }
        let name = if matches!(format, Format::Tar) {
            name.trim_start_matches("./")
        } else {
            &name
        };
        if matches!(format, Format::Tar)
            && matches!(name, "." | "")
            && kind == libc::S_IFDIR
            && !root_seen
        {
            root_seen = true;
            continue;
        }
        if !matches!(kind, libc::S_IFREG | libc::S_IFDIR) {
            return Err(format!("Unsupported archive entry {name:?}"));
        }
        let mut file = if raw {
            raw_file
                .take()
                .ok_or("Unexpected extra compressed stream entry")?
        } else {
            let name = safe_name(name)?;
            let relative = Path::new(name);
            let directory = kind == libc::S_IFDIR;
            match paths.entry(relative.to_owned()) {
                Entry::Vacant(item) => {
                    item.insert((directory, true));
                }
                Entry::Occupied(mut item) if directory && *item.get() == (true, false) => {
                    item.insert((true, true));
                }
                Entry::Occupied(_) => return Err(format!("Duplicate archive path {name:?}")),
            }
            for parent in relative
                .ancestors()
                .skip(1)
                .take_while(|p| !p.as_os_str().is_empty())
            {
                if !paths.entry(parent.to_owned()).or_insert((true, false)).0 {
                    return Err(format!("Archive entry has a file as parent: {name:?}"));
                }
            }
            // Count implicit directories and leave one slot for the output root.
            if paths.len() >= MAX_ENTRIES {
                return Err("Archive entry limit exceeded".into());
            }
            let output = target.join(relative);
            if directory {
                fs::create_dir_all(&output).map_err(|e| e.to_string())?;
                meter.entries += 1;
                meter.report(reader.input_bytes(), false);
                continue;
            }
            fs::create_dir_all(output.parent().unwrap()).map_err(|e| e.to_string())?;
            output_file(&output)?
        };
        let start = bytes;
        loop {
            meter.check()?;
            let length = reader.read(&mut buffer)?;
            if length == 0 {
                break;
            }
            bytes += length as u64;
            if bytes > MAX_BYTES {
                return Err("Archive expanded size limit exceeded".into());
            }
            file.write_all(&buffer[..length])
                .map_err(|e| e.to_string())?;
            meter.report(reader.input_bytes(), false);
        }
        if size.is_some_and(|size| size != bytes - start) {
            return Err("Archive entry size does not match its header".into());
        }
        meter.entries += 1;
    }
    reader.close()?;
    if filter == Filter::Gzip {
        // libarchive's gzip filter does not check trailer checksums.
        input.rewind().map_err(|e| e.to_string())?;
        let mut decoder = flate2::read::MultiGzDecoder::new(&mut input);
        let limit = MAX_BYTES + if raw { 0 } else { 1024 * 1024 * 1024 };
        let mut verified = 0;
        loop {
            meter.check()?;
            let length = decoder
                .read(&mut buffer)
                .map_err(|e| format!("Invalid gzip stream: {e}"))?;
            if length == 0 {
                break;
            }
            verified += length as u64;
            if verified > limit {
                return Err("Gzip stream expanded size limit exceeded".into());
            }
        }
    }
    let after = input.metadata().map_err(|e| e.to_string())?;
    if (
        after.len(),
        after.mtime(),
        after.mtime_nsec(),
        after.ctime(),
        after.ctime_nsec(),
    ) != (
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    ) {
        return Err("Archive input changed during extraction".into());
    }
    meter.report(meter.total, true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Workspace {
        Workspace::new(&std::env::temp_dir().canonicalize().unwrap()).unwrap()
    }

    fn paths(path: &Path) -> Vec<String> {
        vec![path.to_str().unwrap().to_owned()]
    }

    #[test]
    fn zip_round_trip_and_confirmed_overwrite_preserve_sources() {
        let root = fixture();
        let input = root.path.join("reports");
        let nested = input.join("nested");
        fs::create_dir_all(nested.join("empty")).unwrap();
        fs::write(nested.join(".café"), b"budget").unwrap();
        let sources = paths(&input);
        let target = destination(ArchiveMode::Compress, &sources, &root.path).unwrap();
        let flag = AtomicBool::new(false);
        fs::write(&target, b"previous archive").unwrap();

        let conflict = run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &[],
            &flag,
            |_| {},
        )
        .unwrap()
        .conflicts;
        assert_eq!(conflict.len(), 1);
        assert_eq!(fs::read(&target).unwrap(), b"previous archive");

        let stale = conflict.clone();
        fs::write(&target, b"edited archive").unwrap();
        assert!(run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &stale,
            &flag,
            |_| {}
        )
        .is_err());
        assert_eq!(fs::read(&target).unwrap(), b"edited archive");

        let conflict = run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &[],
            &flag,
            |_| {},
        )
        .unwrap()
        .conflicts;
        let mut events = Vec::new();
        let result = run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &conflict,
            &flag,
            |event| events.push(event),
        )
        .unwrap();
        assert!(
            result.failures.is_empty(),
            "{}",
            result
                .failures
                .first()
                .map(|f| f.message.as_str())
                .unwrap_or_default()
        );
        assert_eq!(result.changed_destinations, [target.clone()]);
        assert_eq!(events.last(), Some(&[4, 6, 6, 4]));
        assert_eq!(fs::read(nested.join(".café")).unwrap(), b"budget");

        let renamed = root.path.join("unpacked.zip");
        fs::rename(&target, &renamed).unwrap();
        let archives = paths(&renamed);
        let extracted = destination(ArchiveMode::Extract, &archives, &root.path).unwrap();
        let result = run(
            ArchiveMode::Extract,
            &archives,
            &root.path,
            &extracted,
            &[],
            &flag,
            |_| {},
        )
        .unwrap();
        assert_eq!(result.changed_destinations, [extracted.clone()]);
        assert_eq!(
            fs::read(extracted.join("reports/nested/.café")).unwrap(),
            b"budget"
        );
        assert!(extracted.join("reports/nested/empty").is_dir());
    }

    #[test]
    fn rejects_unsafe_entries_without_publishing_output() {
        let root = fixture();
        for (index, name) in ["../outside", "/absolute", "folder\\escape"]
            .into_iter()
            .enumerate()
        {
            let archive = root.path.join(format!("invalid-{index}.tar"));
            let file = output_file(&archive).unwrap();
            let mut writer =
                native::Handle::writer(file.as_raw_fd(), Format::Tar, Filter::None).unwrap();
            writer.header(name, libc::S_IFREG | 0o600, 6, 0).unwrap();
            writer.write(b"unsafe").unwrap();
            writer.finish_entry().unwrap();
            writer.close().unwrap();
            let sources = paths(&archive);
            let output = destination(ArchiveMode::Extract, &sources, &root.path).unwrap();
            assert!(run(
                ArchiveMode::Extract,
                &sources,
                &root.path,
                &output,
                &[],
                &AtomicBool::new(false),
                |_| {}
            )
            .is_err());
            assert!(!output.exists());
            assert!(!root.path.join("outside").exists());
        }
        assert_eq!(fs::read_dir(&root.path).unwrap().count(), 3);
    }

    #[test]
    fn extracts_additional_container_and_stream_formats() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let samples = [
            ("bundle.tgz", "H4sIAAAAAAAC/8ssSc1loDEwAAIzExMwDQTotIGBIRIbLG5mZmjKoGDAQAdQWlySWAS0kmFkgrTMipLSolQuhlEwCkbBKBgFIwoAAF2G4gMACAAA", true),
            ("bundle.tar.bz2", "QlpoOTFBWSZTWZW4PtEAAC1bgMqQQABnAAAEYyIeQAgoIABUU0AAA0ZBJIjajTRpoA1nP0PgINOaZDzaSBgtCkdWRFhFYIhtWbSBrQQNAIxqJIIjia6JT8XckU4UJCVuD7RA", true),
            ("bundle.7z", "N3q8ryccAARvxzppDAAAAAAAAABGAAAAAAAAAJe9BzIBAAdmaXh0dXJlCgABBAYAAQkMAAcLAQABISEBAAwIAAgKAawsYHUAAAUBGQwAAAAAAAAAAAAAAAARCwBpAHQAZQBtAAAAGQAVBgEAIIC0gQAA", true),
            ("stream.gz", "H4sIAAAAAAAC/0vLrCgpLUrlAgCsLGB1CAAAAA==", false),
            ("stream.xz", "/Td6WFoAAATm1rRGAgAhARYAAAB0L+WjAQAHZml4dHVyZQoAnJRgVQqng+QAASAIuxnZux+2830BAAAAAARZWg==", false),
            ("stream.bz2", "QlpoOTFBWSZTWV3CqD8AAAFBgAAQAyAWQCAAIgaaehDAjO1eBBdyRThQkF3CqD8=", false),
            ("empty.gz", "H4sIAAAAAAAC/wMAAAAAAAAAAAA=", false),
        ];
        for (name, encoded, folder) in samples {
            let root = fixture();
            let archive = root.path.join(name);
            fs::write(&archive, STANDARD.decode(encoded).unwrap()).unwrap();
            let started = std::time::SystemTime::now();
            let output = extract_fixture(&root, &archive).unwrap();
            let modified = fs::metadata(&output).unwrap().modified().unwrap();
            assert!(modified >= started - std::time::Duration::from_secs(1));
            let expected_name = name.split('.').next().unwrap();
            assert_eq!(output, root.path.join(expected_name));
            let output = output.join(if folder { "item" } else { expected_name });
            assert_eq!(
                fs::read(output).unwrap(),
                if name == "empty.gz" {
                    &b""[..]
                } else {
                    &b"fixture\n"[..]
                },
                "{name}"
            );
        }
    }

    fn extract_fixture(root: &Workspace, archive: &Path) -> Result<PathBuf, String> {
        let sources = paths(archive);
        let output = destination(ArchiveMode::Extract, &sources, &root.path)?;
        let result = run(
            ArchiveMode::Extract,
            &sources,
            &root.path,
            &output,
            &[],
            &AtomicBool::new(false),
            |_| {},
        )?;
        assert_eq!(result.changed_destinations, [output.clone()]);
        Ok(output)
    }

    #[test]
    fn compresses_inputs_from_different_folders_into_a_chosen_directory() {
        let root = fixture();
        let first = root.path.join("one");
        let second = root.path.join("two");
        let output = root.path.join("output");
        for directory in [&first, &second, &output] {
            fs::create_dir(directory).unwrap();
        }
        let a = first.join("a.txt");
        let b = second.join("b.txt");
        fs::write(&a, b"first").unwrap();
        fs::write(&b, b"second").unwrap();
        let sources = vec![
            a.to_str().unwrap().to_owned(),
            b.to_str().unwrap().to_owned(),
        ];
        let target = destination(ArchiveMode::Compress, &sources, &output).unwrap();
        run(
            ArchiveMode::Compress,
            &sources,
            &output,
            &target,
            &[],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        let extracted = destination(ArchiveMode::Extract, &paths(&target), &output).unwrap();
        run(
            ArchiveMode::Extract,
            &paths(&target),
            &output,
            &extracted,
            &[],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(fs::read(extracted.join("a.txt")).unwrap(), b"first");
        assert_eq!(fs::read(extracted.join("b.txt")).unwrap(), b"second");
        assert!(destination(ArchiveMode::Compress, &paths(&first), &first).is_err());
    }

    #[test]
    fn tar_round_trips_preserve_unicode_and_empty_directories() {
        for mode in [ArchiveMode::CompressTarGz, ArchiveMode::CompressTarXz] {
            let root = fixture();
            let input = root.path.join("reports");
            fs::create_dir_all(input.join("empty")).unwrap();
            fs::write(input.join("café"), b"report").unwrap();
            let sources = paths(&input);
            let target = destination(mode, &sources, &root.path).unwrap();
            let result = run(
                mode,
                &sources,
                &root.path,
                &target,
                &[],
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap();
            assert_eq!(result.changed_destinations, [target.clone()]);
            let renamed = root.path.join(
                target
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .replace("reports", "unpacked"),
            );
            fs::rename(target, &renamed).unwrap();
            let output = extract_fixture(&root, &renamed).unwrap();
            assert_eq!(fs::read(output.join("reports/café")).unwrap(), b"report");
            assert!(output.join("reports/empty").is_dir());
        }
    }

    #[test]
    fn extract_rejects_a_mislabeled_stream_and_corrupt_archive() {
        let root = fixture();
        for name in ["invalid.gz", "invalid.zip"] {
            let archive = root.path.join(name);
            fs::write(&archive, b"not an archive").unwrap();
            assert!(extract_fixture(&root, &archive).is_err(), "{name}");
            assert!(!root.path.join("invalid").exists());
        }
    }

    #[test]
    fn rejects_links_and_special_members() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let samples = [
            ("symlink", "H4sIAAAAAAAC/yvNK05MS2WgKTAAAjMTEzANBOg0JtvQwNTYjEHBKL+0pDgzhbauKy0uSSwCWs8wCkbBKBgFIwsAANaEJYIABgAA"),
            ("hardlink", "H4sIAAAAAAAC/yvNK05MS2WgKTAAAjMTEzANBOg0JtvQwNTYlEHBML+0pDgzhbauKy0uSSwCWs8wCkbBKBgFIwsAAC5RS8AABgAA"),
            ("fifo", "H4sIAAAAAAAC/yvNK05MS2WgKTAAAjMTEzANBOg0Fra5oYkpg4IZAx1AaXFJYhHQSoZRMApGwSgYWQAAwQwkHwAGAAA="),
        ];
        let root = fixture();
        for (name, encoded) in samples {
            let archive = root.path.join(format!("{name}.tar.gz"));
            fs::write(&archive, STANDARD.decode(encoded).unwrap()).unwrap();
            assert!(extract_fixture(&root, &archive).is_err(), "{name}");
            assert!(!root.path.join(name).exists());
        }
    }

    #[test]
    fn rejects_a_gzip_stream_with_a_bad_checksum() {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let root = fixture();
        let archive = root.path.join("bad.gz");
        let mut bytes = STANDARD
            .decode("H4sIAAAAAAACA0vLrCgpLUrlAgBCUbdsCAAAAA==")
            .unwrap();
        let checksum = bytes.len() - 8;
        bytes[checksum] ^= 1;
        fs::write(&archive, bytes).unwrap();
        let error = extract_fixture(&root, &archive).unwrap_err();
        assert!(error.contains("Invalid gzip stream"), "{error}");
        assert!(!root.path.join("bad").exists());
    }

    #[test]
    fn cancelled_zip_keeps_previous_output_and_cleans_staging() {
        let root = fixture();
        let source = root.path.join("source.txt");
        fs::write(&source, vec![0; 1024 * 1024]).unwrap();
        let sources = paths(&source);
        let target = destination(ArchiveMode::Compress, &sources, &root.path).unwrap();
        fs::write(&target, b"previous archive").unwrap();
        let flag = AtomicBool::new(false);
        let conflict = run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &[],
            &flag,
            |_| {},
        )
        .unwrap()
        .conflicts;
        let result = run(
            ArchiveMode::Compress,
            &sources,
            &root.path,
            &target,
            &conflict,
            &flag,
            |_| {
                flag.store(true, Ordering::Release);
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"previous archive");
        assert_eq!(fs::read_dir(&root.path).unwrap().count(), 2);
        assert!(destination(ArchiveMode::Compress, &paths(&target), &root.path).is_err());
    }
}
