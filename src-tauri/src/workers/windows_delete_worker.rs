use crate::delete_result::{DeleteFailure, DeleteResult};
use crate::windows_paths::{hold_directory, open_entry};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::ERROR_HANDLE_EOF;
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, FileStreamInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, FILE_STREAM_INFO,
};

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 128;

#[derive(PartialEq, Eq)]
pub(crate) struct Identity {
    volume: u32,
    index: u64,
    created: u64,
}

struct Entry {
    name: String,
    identity: Identity,
    children: Vec<Entry>,
}

pub struct DeletePlan {
    parent: PathBuf,
    entries: Vec<Entry>,
    failures: Vec<DeleteFailure>,
    total: usize,
    _ancestors: Vec<File>,
}

pub fn scan(
    parent: &Path,
    names: &[String],
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> io::Result<DeletePlan> {
    let ancestors = hold_directory(parent, cancelled)?;
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut visited = 0;
    let mut total = 0;
    for name in names {
        let before = visited;
        match scan_entry(parent, name, 0, cancelled, &mut visited, &mut progress) {
            Ok(entry) => {
                total += visited - before;
                entries.push(entry);
            }
            Err(error) if cancelled.load(Ordering::Acquire) => return Err(error),
            Err(error) => failures.push(DeleteFailure {
                name: name.clone(),
                message: error.to_string(),
            }),
        }
    }
    Ok(DeletePlan {
        parent: parent.to_owned(),
        entries,
        failures,
        total,
        _ancestors: ancestors,
    })
}

pub(crate) fn identity(file: &File) -> io::Result<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Delete does not traverse reparse points"));
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err(io::Error::other(
            "The filesystem did not provide a file identity",
        ));
    }
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        index,
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    })
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn scan_entry(
    parent: &Path,
    name: &str,
    depth: usize,
    cancelled: &AtomicBool,
    visited: &mut usize,
    progress: &mut impl FnMut(usize),
) -> io::Result<Entry> {
    check_cancelled(cancelled)?;
    if depth >= MAX_DEPTH || *visited >= MAX_ENTRIES {
        return Err(io::Error::other("Delete exceeds the entry or depth limit"));
    }
    crate::validate_entry_name(name).map_err(io::Error::other)?;
    *visited += 1;
    progress(*visited);
    let path = parent.join(name);
    let file = open_entry(&path, FILE_READ_ATTRIBUTES)?;
    let identity = identity(&file)?;
    let mut children = Vec::new();
    if file.metadata()?.is_dir() {
        for child in fs::read_dir(&path)? {
            let name = child?
                .file_name()
                .into_string()
                .map_err(|_| io::Error::other("Unsupported entry name"))?;
            children.push(scan_entry(
                &path,
                &name,
                depth + 1,
                cancelled,
                visited,
                progress,
            )?);
        }
    }
    Ok(Entry {
        name: name.to_owned(),
        identity,
        children,
    })
}

fn delete_entry(
    parent: &Path,
    entry: &Entry,
    verified_destination: Option<&Path>,
    cancelled: &AtomicBool,
    removed: &mut impl FnMut(),
) -> io::Result<()> {
    check_cancelled(cancelled)?;
    let path = parent.join(&entry.name);
    let access = if verified_destination.is_some() {
        FILE_GENERIC_READ
    } else {
        FILE_READ_ATTRIBUTES
    };
    let file = open_entry(&path, DELETE | access)?;
    if identity(&file)? != entry.identity {
        return Err(io::Error::other(format!(
            "Entry changed after scanning: {}",
            path.display()
        )));
    }
    let target = verified_destination.map(|folder| folder.join(&entry.name));
    let _verified = target
        .as_deref()
        .map(|target| verify_copy(&file, target, cancelled))
        .transpose()?;
    for child in &entry.children {
        delete_entry(&path, child, target.as_deref(), cancelled, removed)?;
    }
    check_cancelled(cancelled)?;
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    drop(file);
    removed();
    Ok(())
}

fn verify_copy(source: &File, target: &Path, cancelled: &AtomicBool) -> io::Result<File> {
    let destination = open_entry(target, FILE_GENERIC_READ)?;
    identity(&destination)?;
    let source_metadata = source.metadata()?;
    let destination_metadata = destination.metadata()?;
    ensure_unnamed_stream_only(source)?;
    if source_metadata.is_dir() && destination_metadata.is_dir() {
        return Ok(destination);
    }
    if !source_metadata.is_file()
        || !destination_metadata.is_file()
        || source_metadata.len() != destination_metadata.len()
    {
        return Err(io::Error::other(
            "Published move destination does not match the source",
        ));
    }
    compare_bytes(source, &destination, source_metadata.len(), cancelled)?;
    Ok(destination)
}

pub(crate) fn compare_bytes(
    mut source: &File,
    mut copied: &File,
    mut left: u64,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    let mut source_bytes = vec![0; 128 * 1024];
    let mut copied_bytes = vec![0; source_bytes.len()];
    while left > 0 {
        check_cancelled(cancelled)?;
        let count = left.min(source_bytes.len() as u64) as usize;
        source.read_exact(&mut source_bytes[..count])?;
        copied.read_exact(&mut copied_bytes[..count])?;
        if source_bytes[..count] != copied_bytes[..count] {
            return Err(io::Error::other(
                "Published move destination does not match the source bytes",
            ));
        }
        left -= count as u64;
    }
    Ok(())
}

fn ensure_unnamed_stream_only(file: &File) -> io::Result<()> {
    let mut data = [0u64; 128];
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStreamInfo,
            data.as_mut_ptr().cast(),
            size_of_val(&data) as u32,
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) {
            Ok(())
        } else {
            Err(error)
        };
    }
    let entry = unsafe { &*data.as_ptr().cast::<FILE_STREAM_INFO>() };
    let unnamed = [
        b':' as u16,
        b':' as u16,
        b'$' as u16,
        b'D' as u16,
        b'A' as u16,
        b'T' as u16,
        b'A' as u16,
    ];
    if entry.NextEntryOffset == 0 && entry.StreamNameLength as usize == size_of_val(&unnamed) {
        let name = unsafe {
            let start = data
                .as_ptr()
                .cast::<u8>()
                .add(std::mem::offset_of!(FILE_STREAM_INFO, StreamName));
            std::slice::from_raw_parts(start.cast::<u16>(), unnamed.len())
        };
        if name == unnamed {
            return Ok(());
        }
    }
    Err(io::Error::other(
        "The source has Windows alternate data streams that the copy cannot preserve",
    ))
}

impl DeletePlan {
    pub fn total(&self) -> usize {
        self.total
    }

    pub fn execute(
        self,
        cancelled: &AtomicBool,
        progress: impl FnMut(usize, usize),
    ) -> DeleteResult {
        self.execute_with_destination(None, cancelled, progress)
    }

    // Validate the complete plan without deleting anything. Cleanup repeats
    // the identity and byte checks because the provider may change meanwhile.
    pub(crate) fn verify_destination(
        &self,
        target: &Path,
        cancelled: &AtomicBool,
    ) -> io::Result<()> {
        fn check(
            parent: &Path,
            target: &Path,
            entry: &Entry,
            cancelled: &AtomicBool,
        ) -> io::Result<()> {
            check_cancelled(cancelled)?;
            let path = parent.join(&entry.name);
            let file = open_entry(&path, FILE_GENERIC_READ)?;
            if identity(&file)? != entry.identity {
                return Err(io::Error::other("Move source changed after scanning"));
            }
            let target = target.join(&entry.name);
            let _verified = verify_copy(&file, &target, cancelled)?;
            if file.metadata()?.is_dir() {
                let mut count = 0;
                for child in fs::read_dir(&path)? {
                    check_cancelled(cancelled)?;
                    child?;
                    count += 1;
                }
                if count != entry.children.len() {
                    return Err(io::Error::other(
                        "Move source folder changed after scanning",
                    ));
                }
                for child in &entry.children {
                    check(&path, &target, child, cancelled)?;
                }
            }
            Ok(())
        }
        self.ensure_scanned()?;
        for entry in &self.entries {
            check(&self.parent, target, entry, cancelled)?;
        }
        Ok(())
    }

    pub(crate) fn ensure_scanned(&self) -> io::Result<()> {
        if let Some(failure) = self.failures.first() {
            return Err(io::Error::other(failure.message.clone()));
        }
        Ok(())
    }

    pub(crate) fn execute_with_destination(
        self,
        verified_destination: Option<&Path>,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> DeleteResult {
        let mut result = DeleteResult {
            completed: Vec::new(),
            failures: self.failures,
            cancelled: false,
            removed: 0,
            total: self.total,
        };
        for entry in self.entries {
            if cancelled.load(Ordering::Acquire) {
                result.cancelled = true;
                break;
            }
            match delete_entry(
                &self.parent,
                &entry,
                verified_destination,
                cancelled,
                &mut || {
                    result.removed += 1;
                    progress(result.removed, result.total);
                },
            ) {
                Ok(()) => result.completed.push(entry.name),
                Err(_) if cancelled.load(Ordering::Acquire) => {
                    result.cancelled = true;
                    break;
                }
                Err(error) => result.failures.push(DeleteFailure {
                    name: entry.name,
                    message: error.to_string(),
                }),
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_unc_parent_before_checking_cancellation() {
        let parent = Path::new(r"\\server\share\folder");
        let error = scan(
            parent,
            &["Report.txt".into()],
            &AtomicBool::new(true),
            |_| {},
        )
        .err()
        .expect("a cancelled scan should fail without contacting the share");
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    }

    #[test]
    fn deletes_selected_trees_and_preserves_unselected_siblings() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        fs::write(root.join("keep.txt"), b"keep")?;
        fs::write(root.join("file.txt"), b"delete")?;
        fs::create_dir_all(root.join("full/nested"))?;
        fs::write(root.join("full/nested/report.txt"), b"delete")?;
        let cancelled = AtomicBool::new(false);
        let plan = scan(
            root,
            &["file.txt".into(), "full".into()],
            &cancelled,
            |_| {},
        )?;
        assert_eq!(plan.total(), 4);
        let result = plan.execute(&cancelled, |_, _| {});
        assert_eq!(result.completed, ["file.txt", "full"]);
        assert_eq!(result.removed, 4);
        assert!(result.failures.is_empty());
        assert_eq!(fs::read_dir(root)?.count(), 1);
        assert_eq!(fs::read(root.join("keep.txt"))?, b"keep");
        Ok(())
    }

    #[test]
    fn refuses_replaced_entries_and_preserves_new_children() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        fs::create_dir(root.join("full"))?;
        let original = root.join("full/original.txt");
        fs::write(&original, b"original")?;
        let cancelled = AtomicBool::new(false);
        let plan = scan(root, &["full".into()], &cancelled, |_| {})?;
        fs::rename(&original, root.join("outside.txt"))?;
        fs::write(&original, b"replacement")?;
        let result = plan.execute(&cancelled, |_, _| {});
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.removed, 0);
        assert_eq!(fs::read(&original)?, b"replacement");
        assert_eq!(fs::read(root.join("outside.txt"))?, b"original");

        let plan = scan(root, &["full".into()], &cancelled, |_| {})?;
        fs::write(root.join("full/new.txt"), b"new")?;
        let result = plan.execute(&cancelled, |_, _| {});
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.removed, 1);
        assert_eq!(fs::read(root.join("full/new.txt"))?, b"new");
        Ok(())
    }

    #[test]
    fn cancellation_stops_before_removing_another_entry() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let folder = fixture.path().join("full");
        fs::create_dir(&folder)?;
        fs::write(folder.join("first.txt"), b"first")?;
        fs::write(folder.join("second.txt"), b"second")?;
        let cancelled = AtomicBool::new(false);
        let plan = scan(fixture.path(), &["full".into()], &cancelled, |_| {})?;
        let result = plan.execute(&cancelled, |_, _| cancelled.store(true, Ordering::Release));
        assert!(result.cancelled);
        assert_eq!(result.removed, 1);
        assert!(result.completed.is_empty());
        assert_eq!(fs::read_dir(folder)?.count(), 1);
        Ok(())
    }

    #[test]
    fn move_cleanup_keeps_the_source_if_published_bytes_differ() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let destination = root.join("Destination");
        fs::create_dir(&destination)?;
        fs::write(root.join("source.txt"), b"original")?;
        fs::write(destination.join("source.txt"), b"modified")?;
        let cancelled = AtomicBool::new(false);
        let plan = scan(root, &["source.txt".into()], &cancelled, |_| {})?;
        let result = plan.execute_with_destination(Some(&destination), &cancelled, |_, _| {});
        assert_eq!(result.removed, 0);
        assert!(result.failures[0]
            .message
            .contains("does not match the source bytes"));
        assert_eq!(fs::read(root.join("source.txt"))?, b"original");
        assert_eq!(fs::read(destination.join("source.txt"))?, b"modified");
        Ok(())
    }
}
