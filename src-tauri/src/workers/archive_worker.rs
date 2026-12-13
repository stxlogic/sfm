use super::copy_worker::{self, CopyConflict, CopyResult};
use crate::copy_result::CopyFailure;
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

fn unique_extraction_target(directory: &Path, name: &str) -> Result<PathBuf, String> {
    for index in 0..100_000 {
        let candidate = if index == 0 {
            name.to_owned()
        } else {
            format!("{name} ({index})")
        };
        crate::validate_entry_name(&candidate)?;
        let target = directory.join(candidate);
        match fs::symlink_metadata(&target) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(target),
            Ok(_) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("No available extraction folder name".into())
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
    let target = if matches!(mode, ArchiveMode::Extract) {
        unique_extraction_target(directory, &name)?
    } else {
        directory.join(name)
    };
    let existing = match fs::symlink_metadata(&target) {
        Ok(existing) => Some(existing),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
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
    progress: impl FnMut(ArchiveProgress),
) -> Result<CopyResult, String> {
    let original = &sources[0];
    // Pin the output selected while the operation held its path reservation.
    if destination(mode, sources, directory)? != target {
        return Err("Archive destination changed".into());
    }
    let expected = match fs::symlink_metadata(target) {
        Ok(_) => Some(copy_worker::overwrite_version(target, flag).map_err(|e| e.to_string())?),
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
                merge: None,
                rename: None,
                incompatible: false,
                source: original.clone(),
                destination: target.to_string_lossy().into_owned(),
                expected,
            }],
            ..Default::default()
        });
    }
    let smb = matches!(
        crate::common::devices::filesystem_type(directory).as_deref(),
        Some("cifs" | "smb3")
    );
    let direct = smb && overwrites.is_empty();
    let parent_lock = direct
        .then(|| copy_worker::lock_destination(directory))
        .transpose()
        .map_err(|error| error.to_string())?;
    let parent = parent_lock.as_ref().map(|lock| &lock.0);
    let anchored_parent = parent.map(fd_path);
    let workspace = Workspace::new(anchored_parent.as_deref().unwrap_or(directory))
        .map_err(|e| e.to_string())?;
    if !matches!(mode, ArchiveMode::Extract) {
        crate::common::devices::check_write_space(&workspace.directory, 1)
            .map_err(|error| error.to_string())?;
    }
    let name = target.file_name().ok_or("Invalid Archive destination")?;
    let output = directory
        .join(workspace.path.file_name().unwrap())
        .join(name);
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
    #[cfg(test)]
    let started = std::time::Instant::now();
    match mode {
        ArchiveMode::Extract => {
            let source = Path::new(&canonical_sources[0]);
            let (_, format, filter) = extraction(source.file_name().unwrap().to_str().unwrap())?;
            unpack(source, &anchored_output, format, filter, direct, &mut meter)?;
        }
        _ => pack(
            mode,
            &canonical_sources,
            &anchored_output,
            direct,
            &mut meter,
        )?,
    }
    meter.check()?;
    if !workspace.is_current() {
        return Err("Archive workspace changed before commit".into());
    }
    (meter.progress)(ArchiveProgress::Finalizing { smb });
    meter.check()?;
    if let Some(parent) = parent {
        let mut result = CopyResult::default();
        let names = std::collections::HashSet::from([name]);
        result.recovery = copy_worker::recover_directory(
            directory,
            parent,
            flag,
            Some(&names),
            &mut result.changed_destinations,
        )
        .map_err(|error| error.to_string())?;
        workspace
            .directory
            .sync_all()
            .map_err(|error| error.to_string())?;
        if matches!(mode, ArchiveMode::Extract) {
            // Freshly synced SMB directories can spend about 35 seconds in
            // rename. A short delay lets the client settle before publication.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) {
                meter.check()?;
                std::thread::sleep(remaining.min(std::time::Duration::from_millis(100)));
            }
        }
        let metadata = parent.metadata().map_err(|error| error.to_string())?;
        let current = fs::symlink_metadata(directory).map_err(|error| error.to_string())?;
        if (metadata.dev(), metadata.ino()) != (current.dev(), current.ino())
            || !workspace.is_current()
        {
            return Err("Archive destination or workspace changed before commit".into());
        }
        meter.check()?;
        #[cfg(test)]
        let publish_started = std::time::Instant::now();
        let publication =
            crate::common::libfs::rename_noreplace(&anchored_output, &fd_path(parent).join(name));
        #[cfg(test)]
        eprintln!(
            "SMB archive staging and validation: {:?}; publication: {:?}",
            publish_started.duration_since(started),
            publish_started.elapsed(),
        );
        match publication {
            Ok(()) => {
                result.changed_destinations.push(target.to_owned());
                result.completed.push(target.to_string_lossy().into_owned());
                if let Err(error) = parent.sync_all() {
                    result.failures.push(CopyFailure {
                        source: original.clone(),
                        message: format!(
                            "Archive published, but the destination could not be synced: {error}"
                        ),
                    });
                }
            }
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && !matches!(mode, ArchiveMode::Extract) =>
            {
                result.conflicts.push(CopyConflict {
                    merge: None,
                    rename: None,
                    incompatible: false,
                    source: original.clone(),
                    destination: target.to_string_lossy().into_owned(),
                    expected: copy_worker::overwrite_version(target, flag)
                        .map_err(|error| error.to_string())?,
                });
            }
            Err(error) => result.failures.push(CopyFailure {
                source: original.clone(),
                message: format!("Could not publish archive output: {error}"),
            }),
        }
        return Ok(result);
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

#[derive(Debug, PartialEq)]
pub enum ArchiveProgress {
    Processing([u64; 4]),
    Finalizing { smb: bool },
}

struct Meter<'a, F> {
    flag: &'a AtomicBool,
    progress: F,
    total: u64,
    total_entries: u64,
    entries: u64,
    last: Option<std::time::Instant>,
}

impl<'a, F: FnMut(ArchiveProgress)> Meter<'a, F> {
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
            (self.progress)(ArchiveProgress::Processing([
                self.entries,
                bytes.min(self.total),
                self.total,
                self.total_entries,
            ]));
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

fn archive_input_name(path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .ok_or_else(|| "Archive input has no file name".to_owned())?
        .to_string_lossy()
        .into_owned();
    safe_name(&name)?;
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
            let child_name = filename.to_string_lossy();
            safe_name(&child_name)
                .map_err(|error| format!("Unsafe archive input name: {error}"))?;
            visit(&child.path(), &format!("{name}/{child_name}"), flag, apply)?;
        }
    }
    Ok(())
}

fn pack(
    mode: ArchiveMode,
    sources: &[String],
    target: &Path,
    sync_output: bool,
    meter: &mut Meter<'_, impl FnMut(ArchiveProgress)>,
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
        let name = archive_input_name(path)?;
        visit(path, &name, flag, &mut scan)?;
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
        let name = archive_input_name(path)?;
        visit(path, &name, flag, &mut write)?;
    }
    if !entries.is_empty() {
        return Err("Archive inputs changed during compression".into());
    }
    meter.check()?;
    writer.close()?;
    if sync_output {
        output.sync_all().map_err(|error| error.to_string())?;
    }
    meter.report(bytes, true);
    Ok(())
}

fn unpack(
    source: &Path,
    target: &Path,
    format: Format,
    filter: Filter,
    sync_output: bool,
    meter: &mut Meter<'_, impl FnMut(ArchiveProgress)>,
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
    let available_space = crate::common::devices::available_write_space(&directory);
    let mut raw_file = if raw {
        let name = target.file_name().ok_or("Missing extraction folder name")?;
        Some(output_file(&target.join(name))?)
    } else {
        None
    };
    let mut paths = HashMap::new();
    let mut root_seen = false;
    let mut bytes = 0u64;
    let mut planned_bytes = 0u64;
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
                let required = planned_bytes.saturating_add(size);
                crate::common::devices::check_available_space(available_space, required)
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
            if size.is_none() {
                let required = planned_bytes.saturating_add(bytes - start);
                crate::common::devices::check_available_space(available_space, required)
                    .map_err(|error| error.to_string())?;
            }
            file.write_all(&buffer[..length])
                .map_err(|e| e.to_string())?;
            meter.report(reader.input_bytes(), false);
        }
        if size.is_some_and(|size| size != bytes - start) {
            return Err("Archive entry size does not match its header".into());
        }
        if sync_output {
            file.sync_all().map_err(|error| error.to_string())?;
        }
        planned_bytes = planned_bytes.saturating_add(bytes - start);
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
    if sync_output {
        let mut folders: Vec<_> = paths
            .iter()
            .filter_map(|(path, (is_directory, _))| is_directory.then_some(path))
            .collect();
        folders.sort_unstable_by_key(|path| std::cmp::Reverse(path.components().count()));
        for folder in folders {
            meter.check()?;
            File::open(target.join(folder))
                .and_then(|file| file.sync_all())
                .map_err(|error| error.to_string())?;
        }
        directory.sync_all().map_err(|error| error.to_string())?;
    }
    meter.report(meter.total, true);
    Ok(())
}

#[cfg(test)]
#[path = "archive_samples.rs"]
mod archive_samples;

#[cfg(test)]
mod tests {
    use super::*;

    struct SmbArchiveFixture(PathBuf);

    impl Drop for SmbArchiveFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Workspace {
        Workspace::new(&std::env::temp_dir().canonicalize().unwrap()).unwrap()
    }

    fn paths(path: &Path) -> Vec<String> {
        vec![path.to_str().unwrap().to_owned()]
    }

    #[cfg(unix)]
    #[test]
    fn archive_input_names_are_safe_for_non_utf8_paths() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let root = fixture();
        let invalid = root.path.join(OsString::from_vec(b"report-\xff".to_vec()));
        fs::write(&invalid, b"data").unwrap();

        let name = archive_input_name(&invalid).unwrap();
        assert_eq!(name, "report-\u{fffd}");
        assert!(safe_name(&name).is_ok());

        fs::remove_dir_all(root.path.clone()).unwrap();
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
        assert!(result.recovery.is_empty());
        assert_eq!(fs::read_dir(&root.path).unwrap().count(), 2);
        assert!(events.contains(&ArchiveProgress::Processing([4, 6, 6, 4])));
        assert_eq!(
            events.last(),
            Some(&ArchiveProgress::Finalizing { smb: false })
        );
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
    fn extraction_chooses_a_new_name_for_directories_files_and_symlinks() {
        use std::os::unix::fs::symlink;

        let root = fixture();
        let archive = root.path.join("bundle.tar");
        let file = output_file(&archive).unwrap();
        let mut writer =
            native::Handle::writer(file.as_raw_fd(), Format::Tar, Filter::None).unwrap();
        writer
            .header("created.txt", libc::S_IFREG | 0o600, 7, 0)
            .unwrap();
        writer.write(b"created").unwrap();
        writer.finish_entry().unwrap();
        writer.close().unwrap();

        fs::create_dir(root.path.join("bundle")).unwrap();
        fs::write(root.path.join("bundle/existing.txt"), b"keep").unwrap();
        fs::write(root.path.join("bundle (1)"), b"keep").unwrap();
        symlink("bundle", root.path.join("bundle (2)")).unwrap();

        let sources = paths(&archive);
        let output = destination(ArchiveMode::Extract, &sources, &root.path).unwrap();
        assert_eq!(output, root.path.join("bundle (3)"));
        let result = run(
            ArchiveMode::Extract,
            &sources,
            &root.path,
            &output,
            &[],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();

        assert_eq!(result.changed_destinations, [output.clone()]);
        assert_eq!(fs::read(output.join("created.txt")).unwrap(), b"created");
        assert_eq!(
            fs::read(root.path.join("bundle/existing.txt")).unwrap(),
            b"keep"
        );
        assert_eq!(fs::read(root.path.join("bundle (1)")).unwrap(), b"keep");
        assert!(fs::symlink_metadata(root.path.join("bundle (2)"))
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    #[ignore = "requires a writable mounted SMB share; set SFM_SMB_TEST_DIR"]
    fn mounted_smb_extracts_tar_gz_without_replacing_existing_output() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let share = PathBuf::from(std::env::var_os("SFM_SMB_TEST_DIR").unwrap())
            .canonicalize()
            .unwrap();
        let filesystem = crate::common::devices::filesystem_type(&share).unwrap();
        assert!(crate::common::devices::network_filesystem(&filesystem));
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = SmbArchiveFixture(share.join(format!(
            ".sfm-smb-archive-test-{}-{nonce}",
            std::process::id()
        )));
        fs::create_dir(&root.0).unwrap();
        let archive = root.0.join("bundle.tar.gz");
        let file = output_file(&archive).unwrap();
        let mut writer =
            native::Handle::writer(file.as_raw_fd(), Format::Tar, Filter::Gzip).unwrap();
        let mut expected = Vec::new();
        for index in 0..80 {
            let mut state = index as u32 + 1;
            let contents: Vec<_> = (0..1024)
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 24) as u8
                })
                .collect();
            let name = format!("entry-{index:03}.dat");
            writer
                .header(&name, libc::S_IFREG | 0o600, contents.len() as u64, 0)
                .unwrap();
            writer.write(&contents).unwrap();
            writer.finish_entry().unwrap();
            expected.push(contents);
        }
        writer.close().unwrap();
        fs::create_dir(root.0.join("bundle")).unwrap();
        fs::write(root.0.join("bundle/keep.txt"), b"keep").unwrap();

        let sources = paths(&archive);
        let output = destination(ArchiveMode::Extract, &sources, &root.0).unwrap();
        assert_eq!(output, root.0.join("bundle (1)"));
        let started = std::time::Instant::now();
        let result = run(
            ArchiveMode::Extract,
            &sources,
            &root.0,
            &output,
            &[],
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        eprintln!(
            "SMB tar.gz extraction ({} bytes, 80 files): {:?}",
            fs::metadata(&archive).unwrap().len(),
            started.elapsed()
        );

        assert_eq!(result.changed_destinations, [output.clone()]);
        assert_eq!(fs::read(root.0.join("bundle/keep.txt")).unwrap(), b"keep");
        for (index, contents) in expected.iter().enumerate() {
            assert_eq!(
                fs::read(output.join(format!("entry-{index:03}.dat"))).unwrap(),
                *contents
            );
        }

        let sources = paths(&archive);
        let compressed = destination(ArchiveMode::Compress, &sources, &root.0).unwrap();
        let flag = AtomicBool::new(false);
        let mut finalizing = false;
        let started = std::time::Instant::now();
        let result = run(
            ArchiveMode::Compress,
            &sources,
            &root.0,
            &compressed,
            &[],
            &flag,
            |event| finalizing |= event == (ArchiveProgress::Finalizing { smb: true }),
        )
        .unwrap();
        eprintln!("SMB ZIP compression: {:?}", started.elapsed());
        assert!(finalizing && result.failures.is_empty());
        assert_eq!(result.changed_destinations, [compressed.clone()]);
        assert_eq!(&fs::read(&compressed).unwrap()[..4], b"PK\x03\x04");

        fs::remove_file(&compressed).unwrap();
        let result = run(
            ArchiveMode::Compress,
            &sources,
            &root.0,
            &compressed,
            &[],
            &flag,
            |event| {
                if event == (ArchiveProgress::Finalizing { smb: true }) {
                    fs::write(&compressed, b"concurrent output").unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(fs::read(&compressed).unwrap(), b"concurrent output");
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
    fn independent_tar_samples_preserve_output_on_cancel_and_publication_race() {
        for (name, bytes) in archive_samples::tar_samples() {
            let root = fixture();
            let source = root.path.join(name);
            fs::write(&source, &bytes).unwrap();
            let previous = extract_fixture(&root, &source).unwrap();
            let member = previous.join("nested/report.txt");
            assert_eq!(fs::read(&member).unwrap(), b"fixture\n");
            fs::write(&member, b"keep").unwrap();
            let sources = paths(&source);
            let mode = ArchiveMode::Extract;
            let target = destination(mode, &sources, &root.path).unwrap();
            assert_eq!(target, root.path.join("bundle (1)"));
            for cancel in [true, false] {
                let flag = AtomicBool::new(false);
                let mut finalizing = false;
                let result = run(mode, &sources, &root.path, &target, &[], &flag, |event| {
                    if matches!(event, ArchiveProgress::Finalizing { .. }) {
                        finalizing = true;
                        if cancel {
                            flag.store(true, Ordering::Release);
                        } else {
                            fs::write(&target, b"other writer").unwrap();
                        }
                    }
                });
                assert!(finalizing);
                if cancel {
                    assert_eq!(result.err().as_deref(), Some("Archive operation cancelled"));
                    assert!(!target.exists());
                } else {
                    let outcome = result.unwrap();
                    assert!(outcome.changed_destinations.is_empty());
                    assert!(!outcome.failures.is_empty() || !outcome.conflicts.is_empty());
                    assert_eq!(fs::read(&target).unwrap(), b"other writer");
                }
                assert_eq!(fs::read(&member).unwrap(), b"keep");
                assert_eq!(fs::read(&source).unwrap(), bytes);
                assert_eq!(
                    fs::read_dir(&root.path).unwrap().count(),
                    if cancel { 2 } else { 3 }
                );
            }
        }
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
