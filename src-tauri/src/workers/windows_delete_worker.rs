use crate::delete_result::{DeleteFailure, DeleteResult};
use crate::windows_paths::{hold_directory, is_drive_path, open_entry};
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
};

pub struct DeletePlan {
    parent: PathBuf,
    names: Vec<String>,
    _ancestors: Vec<File>,
}

pub fn scan(
    parent: &Path,
    names: &[String],
    cancelled: &AtomicBool,
    _progress: impl FnMut(usize),
) -> io::Result<DeletePlan> {
    if !is_drive_path(parent) {
        return Err(io::Error::other("Expected a Windows drive-letter path"));
    }
    let ancestors = hold_directory(parent, cancelled)?;
    Ok(DeletePlan {
        parent: parent.to_owned(),
        names: names.to_vec(),
        _ancestors: ancestors,
    })
}

fn delete_entry(path: &Path) -> io::Result<()> {
    let file = open_entry(path, DELETE)?;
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
    Ok(())
}

impl DeletePlan {
    pub fn total(&self) -> usize {
        self.names.len()
    }

    pub fn execute(
        self,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> DeleteResult {
        let mut result = DeleteResult {
            completed: Vec::new(),
            failures: Vec::new(),
            cancelled: false,
            removed: 0,
            total: self.total(),
        };
        for name in self.names {
            if cancelled.load(Ordering::Acquire) {
                result.cancelled = true;
                break;
            }
            match delete_entry(&self.parent.join(&name)) {
                Ok(()) => {
                    result.completed.push(name);
                    result.removed += 1;
                }
                Err(error) => result.failures.push(DeleteFailure {
                    name,
                    message: error.to_string(),
                }),
            }
            progress(result.removed, result.total);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_DIR_NOT_EMPTY;

    #[test]
    fn deletes_files_and_empty_folders_and_preserves_nonempty_folders() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("sfm-delete-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let outcome = (|| {
            let file = root.join("file.txt");
            let empty = root.join("empty");
            let full = root.join("full");
            std::fs::write(&file, b"delete")?;
            std::fs::create_dir(&empty)?;
            std::fs::create_dir(&full)?;
            std::fs::write(full.join("keep.txt"), b"keep")?;

            assert_eq!(
                delete_entry(&full).unwrap_err().raw_os_error(),
                Some(ERROR_DIR_NOT_EMPTY as i32)
            );
            let cancelled = AtomicBool::new(false);
            let names = ["file.txt".to_owned(), "full".to_owned(), "empty".to_owned()];
            let plan = scan(&root, &names, &cancelled, |_| {})?;
            let result = plan.execute(&cancelled, |_, _| {});
            assert_eq!(result.completed, ["file.txt", "empty"]);
            assert_eq!(result.failures.len(), 1);
            assert_eq!(result.failures[0].name, "full");
            assert!(!file.exists());
            assert!(!empty.exists());
            assert_eq!(std::fs::read(full.join("keep.txt"))?, b"keep");
            Ok(())
        })();
        let cleanup = std::fs::remove_dir_all(root);
        outcome.and(cleanup)
    }
}
