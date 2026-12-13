use super::*;
use flate2::{read::MultiGzDecoder, write::GzEncoder};
use lzma_rust2::{XzOptions, XzReader, XzWriter};

struct CheckedRead<'a, R> {
    input: R,
    cancelled: &'a AtomicBool,
}

impl<R: Read> Read for CheckedRead<'_, R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        // io::copy retries Interrupted, but a cancelled job cannot resume.
        if self.cancelled.load(Ordering::Acquire) {
            return Err(io::Error::other("Archive operation cancelled"));
        }
        self.input.read(bytes)
    }
}

pub fn compress_tar(
    sources: &[String],
    destination: &Path,
    xz: bool,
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
    let name = format!("{stem}.tar.{}", if xz { "xz" } else { "gz" });
    crate::validate_entry_name(&name).map_err(io::Error::other)?;
    let target = destination.join(name);
    let entries = collect_entries(sources, cancelled)?;
    let total = entries
        .iter()
        .fold(0u64, |sum, entry| sum.saturating_add(entry.bytes));
    let mut staged = staged_file(destination, ".sfm-tar-")?;
    let mut write_tar = |output: &mut dyn Write| -> io::Result<()> {
        let mut tar = tar::Builder::new(output);
        let mut bytes = 0u64;
        let mut last = Instant::now();
        progress(0, 0, total, entries.len());
        for (index, entry) in entries.iter().enumerate() {
            check_cancelled(cancelled)?;
            let _parent = hold_directory(entry.path.parent().unwrap(), cancelled)?;
            let file = open_entry(&entry.path, FILE_GENERIC_READ)?;
            let metadata = file.metadata()?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || metadata.is_dir() != entry.directory
            {
                return Err(io::Error::other("Archive input changed"));
            }
            let mut header = tar::Header::new_gnu();
            header.set_mode(if entry.directory { 0o755 } else { 0o644 });
            header.set_size(if entry.directory { 0 } else { metadata.len() });
            header.set_entry_type(if entry.directory {
                tar::EntryType::Directory
            } else {
                tar::EntryType::Regular
            });
            let size = if entry.directory { 0 } else { metadata.len() };
            let track = |count| {
                bytes = bytes.saturating_add(count as u64);
                if last.elapsed().as_millis() >= 100 {
                    progress(index, bytes, total, entries.len());
                    last = Instant::now();
                }
            };
            tar.append_data(
                &mut header,
                &entry.name,
                CheckedRead {
                    input: TrackRead {
                        reader: file.take(size),
                        track,
                    },
                    cancelled,
                },
            )?;
        }
        progress(entries.len(), bytes, total, entries.len());
        tar.finish()
    };
    if xz {
        let mut compressor = XzWriter::new(staged.as_file_mut(), XzOptions::with_preset(3))?;
        write_tar(&mut compressor)?;
        compressor.finish()?;
    } else {
        let mut compressor = GzEncoder::new(staged.as_file_mut(), flate2::Compression::default());
        write_tar(&mut compressor)?;
        compressor.finish()?;
    }
    staged.as_file().sync_all()?;
    check_cancelled(cancelled)?;
    staged
        .persist_noclobber(&target)
        .map_err(|error| error.error)?;
    Ok(target)
}

struct TrackRead<R, F> {
    reader: R,
    track: F,
}

impl<R: Read, F: FnMut(usize)> Read for TrackRead<R, F> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(output)?;
        (self.track)(count);
        Ok(count)
    }
}

pub fn extract_other(
    source: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, u64, u64, usize),
) -> io::Result<PathBuf> {
    let name = entry_name(source)?;
    let lower = name.to_ascii_lowercase();
    let suffix = [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tgz", ".tar", ".7z", ".gz", ".xz", ".bz2",
    ]
    .into_iter()
    .find(|suffix| lower.ends_with(suffix))
    .ok_or_else(|| io::Error::other("Unsupported archive format"))?;
    let stem = &name[..name.len() - suffix.len()];
    crate::validate_entry_name(stem).map_err(io::Error::other)?;
    let _destination = hold_directory(destination, cancelled)?;
    let target = super::unique_extraction_target(destination, stem)?;
    let _parent = hold_directory(source.parent().unwrap(), cancelled)?;
    let input = open_entry(source, FILE_GENERIC_READ)?;
    let metadata = input.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Expected a regular archive file"));
    }
    let staging = tempfile::Builder::new()
        .prefix(".sfm-archive-")
        .tempdir_in(destination)?;
    let mut output = Extraction {
        root: staging.path(),
        cancelled,
        entries: 0,
        bytes: 0,
        names: HashSet::new(),
    };
    if suffix == ".7z" {
        extract_7z(input, &mut output, &mut progress)?;
    } else {
        let reader: Box<dyn Read> = match suffix {
            ".tar.gz" | ".tgz" | ".gz" => Box::new(MultiGzDecoder::new(input)),
            ".tar.xz" | ".xz" => Box::new(XzReader::new_mem_limit(input, true, 128 * 1024)),
            ".tar.bz2" | ".bz2" => Box::new(bzip2::read::MultiBzDecoder::new(input)),
            _ => Box::new(input),
        };
        let mut reader = CheckedRead {
            input: reader,
            cancelled,
        };
        if suffix.starts_with(".tar") || suffix == ".tgz" {
            extract_tar(&mut reader, &mut output, &mut progress)?;
            // Consume the compressed trailer so integrity checks run before publication.
            let mut trailer = (&mut reader).take(1024 * 1024 + 1);
            if io::copy(&mut trailer, &mut io::sink())? > 1024 * 1024 {
                return Err(io::Error::other("Excess trailing archive data"));
            }
        } else {
            output.entry(stem, false, &mut reader)?;
        }
    }
    check_cancelled(cancelled)?;
    let (entries, bytes) = (output.entries, output.bytes);
    drop(output);
    move_without_replace(staging.path(), &target)?;
    let _ = staging.keep();
    progress(entries, bytes, bytes, entries);
    Ok(target)
}

struct Extraction<'a> {
    root: &'a Path,
    cancelled: &'a AtomicBool,
    entries: usize,
    bytes: u64,
    names: HashSet<String>,
}

impl Extraction<'_> {
    fn entry(&mut self, name: &str, directory: bool, reader: &mut dyn Read) -> io::Result<()> {
        check_cancelled(self.cancelled)?;
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(io::Error::other("Archive exceeds the entry limit"));
        }
        let name = name.trim_end_matches('/');
        if !self.names.insert(name.to_lowercase()) {
            return Err(io::Error::other("Archive contains a duplicate entry"));
        }
        let mut path = self.root.to_path_buf();
        for (depth, component) in name.split('/').enumerate() {
            if depth >= MAX_DEPTH {
                return Err(io::Error::other("Archive exceeds the depth limit"));
            }
            crate::validate_entry_name(component).map_err(io::Error::other)?;
            path.push(component);
        }
        if directory {
            return fs::create_dir_all(path);
        }
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let remaining = MAX_EXTRACTED_BYTES - self.bytes;
        let mut limited = CheckedRead {
            input: reader,
            cancelled: self.cancelled,
        }
        .take(remaining + 1);
        let bytes = io::copy(&mut limited, &mut file)?;
        if bytes > remaining {
            return Err(io::Error::other("Archive exceeds the expanded size limit"));
        }
        self.bytes += bytes;
        file.sync_all()
    }
}

fn extract_tar(
    reader: &mut dyn Read,
    output: &mut Extraction<'_>,
    progress: &mut impl FnMut(usize, u64, u64, usize),
) -> io::Result<()> {
    let mut tar = tar::Archive::new(reader);
    let mut extended_name = None;
    for entry in tar.entries()?.raw(true) {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        if kind.is_pax_local_extensions() || kind.is_pax_global_extensions() {
            if entry.size() > 65_536 {
                return Err(io::Error::other("TAR metadata exceeds the size limit"));
            }
            if let Some(extensions) = entry.pax_extensions()? {
                for extension in extensions {
                    let extension = extension?;
                    let key = extension.key_bytes();
                    if key == b"size" || key == b"linkpath" || key.starts_with(b"GNU.sparse") {
                        return Err(io::Error::other("Unsupported TAR size or link metadata"));
                    }
                    if key == b"path" {
                        if kind.is_pax_global_extensions() || extended_name.is_some() {
                            return Err(io::Error::other("Invalid extended TAR name"));
                        }
                        extended_name =
                            Some(extension.value().map_err(io::Error::other)?.to_owned());
                    }
                }
            }
            continue;
        }
        if kind.is_gnu_longname() {
            if extended_name.is_some() || entry.size() > 65_536 {
                return Err(io::Error::other("Invalid extended TAR name"));
            }
            let mut name = Vec::new();
            entry.read_to_end(&mut name)?;
            if name.last() == Some(&0) {
                name.pop();
            }
            extended_name = Some(String::from_utf8(name).map_err(io::Error::other)?);
            continue;
        }
        if !kind.is_file() && !kind.is_dir() {
            return Err(io::Error::other("Unsupported TAR entry type"));
        }
        if kind.is_dir() && entry.size() != 0 {
            return Err(io::Error::other("A TAR directory contains data"));
        }
        let name = match extended_name.take() {
            Some(name) => name,
            None => String::from_utf8(entry.path_bytes().into_owned()).map_err(io::Error::other)?,
        };
        if entry.size() > MAX_EXTRACTED_BYTES - output.bytes {
            return Err(io::Error::other("Archive exceeds the expanded size limit"));
        }
        let name = name.trim_start_matches("./");
        if kind.is_dir() && matches!(name, "" | ".") {
            continue;
        }
        output.entry(name, kind.is_dir(), &mut entry)?;
        progress(output.entries, output.bytes, 0, 0);
        check_cancelled(output.cancelled)?;
    }
    if extended_name.is_some() {
        return Err(io::Error::other("TAR entry is missing"));
    }
    Ok(())
}

fn extract_7z(
    input: fs::File,
    output: &mut Extraction<'_>,
    progress: &mut impl FnMut(usize, u64, u64, usize),
) -> io::Result<()> {
    let mut reader = sevenz_rust2::ArchiveReader::new_with_memory_limit(
        input,
        sevenz_rust2::Password::empty(),
        128 * 1024,
    )
    .map_err(io::Error::other)?;
    reader
        .for_each_entries(|entry, input| {
            let attributes = entry.windows_attributes();
            let unix_type = attributes >> 16 & 0xf000;
            if entry.is_anti_item()
                || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || !matches!(unix_type, 0 | 0x4000 | 0x8000)
            {
                return Err(io::Error::other("Unsupported 7z entry type").into());
            }
            output.entry(entry.name(), entry.is_directory(), input)?;
            progress(output.entries, output.bytes, 0, 0);
            Ok(true)
        })
        .map_err(io::Error::other)
}

#[cfg(test)]
#[path = "archive_samples.rs"]
mod archive_samples;

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn cancelled_archive_reader_returns_a_non_retryable_error() {
        let cancelled = AtomicBool::new(false);
        let mut reader = CheckedRead {
            input: &b"abc"[..],
            cancelled: &cancelled,
        };
        let mut byte = [0];
        reader.read_exact(&mut byte).unwrap();
        assert_eq!(byte, [b'a']);
        cancelled.store(true, Ordering::Release);
        assert_eq!(
            reader.read(&mut byte).unwrap_err().kind(),
            io::ErrorKind::Other
        );
        assert_eq!(
            io::copy(&mut reader, &mut io::sink()).unwrap_err().kind(),
            io::ErrorKind::Other
        );
        assert_eq!(reader.input, b"bc");
    }

    #[test]
    fn extra_formats_extract_bounded_files() -> io::Result<()> {
        let samples = [
            ("bundle.tgz", "H4sIAAAAAAAC/8ssSc1loDEwAAIzExMwDQTotIGBIRIbLG5mZmjKoGDAQAdQWlySWAS0kmFkgrTMipLSolQuhlEwCkbBKBgFIwoAAF2G4gMACAAA", "item"),
            ("bundle.tar.bz2", "QlpoOTFBWSZTWZW4PtEAAC1bgMqQQABnAAAEYyIeQAgoIABUU0AAA0ZBJIjajTRpoA1nP0PgINOaZDzaSBgtCkdWRFhFYIhtWbSBrQQNAIxqJIIjia6JT8XckU4UJCVuD7RA", "item"),
            ("bundle.7z", "N3q8ryccAARvxzppDAAAAAAAAABGAAAAAAAAAJe9BzIBAAdmaXh0dXJlCgABBAYAAQkMAAcLAQABISEBAAwIAAgKAawsYHUAAAUBGQwAAAAAAAAAAAAAAAARCwBpAHQAZQBtAAAAGQAVBgEAIIC0gQAA", "item"),
            ("stream.gz", "H4sIAAAAAAAC/0vLrCgpLUrlAgCsLGB1CAAAAA==", "stream"),
            ("stream.xz", "/Td6WFoAAATm1rRGAgAhARYAAAB0L+WjAQAHZml4dHVyZQoAnJRgVQqng+QAASAIuxnZux+2830BAAAAAARZWg==", "stream"),
            ("stream.bz2", "QlpoOTFBWSZTWV3CqD8AAAFBgAAQAyAWQCAAIgaaehDAjO1eBBdyRThQkF3CqD8=", "stream"),
        ];
        for (name, encoded, member) in samples {
            let fixture = tempfile::tempdir()?;
            let stem = name.split('.').next().unwrap();
            fs::create_dir(fixture.path().join(stem))?;
            fs::write(fixture.path().join(stem).join("keep.txt"), b"keep")?;
            fs::write(fixture.path().join(format!("{stem} (1)")), b"keep")?;
            let source = fixture.path().join(name);
            fs::write(&source, STANDARD.decode(encoded).unwrap())?;
            let target = extract_other(
                &source,
                fixture.path(),
                &AtomicBool::new(false),
                |_, _, _, _| {},
            )
            .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(target, fixture.path().join(format!("{stem} (2)")));
            assert_eq!(
                fs::read(fixture.path().join(stem).join("keep.txt"))?,
                b"keep"
            );
            assert_eq!(
                fs::read(fixture.path().join(format!("{stem} (1)")))?,
                b"keep"
            );
            assert_eq!(fs::read(target.join(member))?, b"fixture\n", "{name}");
        }
        Ok(())
    }

    #[test]
    fn independent_tar_samples_preserve_output_on_cancel_and_publication_race() -> io::Result<()> {
        for (name, bytes) in archive_samples::tar_samples() {
            let root = tempfile::tempdir()?;
            let source = root.path().join(name);
            fs::write(&source, &bytes)?;
            let previous = extract_other(
                &source,
                root.path(),
                &AtomicBool::new(false),
                |_, _, _, _| {},
            )?;
            let member = previous.join("nested/report.txt");
            assert_eq!(fs::read(&member)?, b"fixture\n");
            fs::write(&member, b"keep")?;
            let target = root.path().join("bundle (1)");
            for cancel in [true, false] {
                let flag = AtomicBool::new(false);
                let mut staged = false;
                let result = extract_other(&source, root.path(), &flag, |_, _, _, _| {
                    staged = true;
                    if cancel {
                        flag.store(true, Ordering::Release);
                    } else {
                        fs::write(&target, b"other writer").unwrap();
                    }
                });
                assert!(staged);
                let error = result.unwrap_err();
                if cancel {
                    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
                    assert!(!target.exists());
                } else {
                    assert_eq!(fs::read(&target)?, b"other writer");
                }
                assert_eq!(fs::read(&member)?, b"keep");
                assert_eq!(fs::read(&source)?, bytes);
                assert_eq!(
                    fs::read_dir(root.path())?.count(),
                    if cancel { 2 } else { 3 }
                );
            }
        }
        Ok(())
    }

    #[test]
    fn tar_gzip_and_xz_round_trip_nested_files() -> io::Result<()> {
        for xz in [false, true] {
            let fixture = tempfile::tempdir()?;
            let source = fixture.path().join("Source");
            let destination = fixture.path().join("Destination");
            fs::create_dir_all(source.join("Nested"))?;
            fs::create_dir(&destination)?;
            fs::write(source.join("Nested/Report.txt"), b"report")?;
            let cancelled = AtomicBool::new(false);
            let archive = compress_tar(
                &[source.to_string_lossy().into_owned()],
                &destination,
                xz,
                &cancelled,
                |_, _, _, _| {},
            )?;
            let extracted = extract_other(&archive, &destination, &cancelled, |_, _, _, _| {})?;
            assert_eq!(
                fs::read(extracted.join("Source/Nested/Report.txt"))?,
                b"report"
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_archive_entries_outside_the_staging_folder() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let mut output = Extraction {
            root: fixture.path(),
            cancelled: &AtomicBool::new(false),
            entries: 0,
            bytes: 0,
            names: HashSet::new(),
        };
        for name in ["../escape", "/absolute", r"folder\escape", "stream:secret"] {
            assert!(output.entry(name, false, &mut io::empty()).is_err());
        }
        assert_eq!(fs::read_dir(fixture.path())?.count(), 0);
        Ok(())
    }
}
