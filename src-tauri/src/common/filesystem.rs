use serde::Serialize;
use std::{fmt, io, time::Duration};

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FsErrorCode {
    InvalidInput,
    NotFound,
    PermissionDenied,
    AlreadyExists,
    NoSpace,
    Unsupported,
    Cancelled,
    TimedOut,
    Busy,
    Io,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsError {
    pub code: FsErrorCode,
    pub operation: &'static str,
    pub path: String,
    pub message: String,
}

impl FsError {
    pub fn new(
        code: FsErrorCode,
        operation: &'static str,
        path: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            operation,
            path: path.to_owned(),
            message: message.into(),
        }
    }

    pub fn io(operation: &'static str, path: &str, error: io::Error) -> Self {
        use io::ErrorKind;
        let code = match error.kind() {
            ErrorKind::InvalidInput | ErrorKind::InvalidData | ErrorKind::NotADirectory => {
                FsErrorCode::InvalidInput
            }
            ErrorKind::NotFound => FsErrorCode::NotFound,
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                FsErrorCode::PermissionDenied
            }
            ErrorKind::AlreadyExists => FsErrorCode::AlreadyExists,
            ErrorKind::StorageFull => FsErrorCode::NoSpace,
            ErrorKind::Unsupported => FsErrorCode::Unsupported,
            ErrorKind::Interrupted => FsErrorCode::Cancelled,
            ErrorKind::TimedOut => FsErrorCode::TimedOut,
            ErrorKind::WouldBlock | ErrorKind::ResourceBusy => FsErrorCode::Busy,
            _ => FsErrorCode::Io,
        };
        Self::new(code, operation, path, error.to_string())
    }

    #[cfg(target_os = "linux")]
    pub fn provider(
        operation: &'static str,
        path: &str,
        error: gio::glib::Error,
        expired: bool,
    ) -> Self {
        use gio::IOErrorEnum;
        let code = match error.kind::<IOErrorEnum>() {
            Some(IOErrorEnum::InvalidArgument | IOErrorEnum::NotDirectory) => {
                FsErrorCode::InvalidInput
            }
            Some(IOErrorEnum::NotFound) => FsErrorCode::NotFound,
            Some(IOErrorEnum::PermissionDenied | IOErrorEnum::ReadOnly) => {
                FsErrorCode::PermissionDenied
            }
            Some(IOErrorEnum::Exists) => FsErrorCode::AlreadyExists,
            Some(IOErrorEnum::NoSpace) => FsErrorCode::NoSpace,
            Some(IOErrorEnum::NotSupported) => FsErrorCode::Unsupported,
            Some(IOErrorEnum::Cancelled) if expired => return Self::timed_out(operation, path),
            Some(IOErrorEnum::Cancelled) => FsErrorCode::Cancelled,
            Some(IOErrorEnum::TimedOut) => return Self::timed_out(operation, path),
            Some(IOErrorEnum::Busy) => FsErrorCode::Busy,
            _ => FsErrorCode::Io,
        };
        Self::new(code, operation, path, error.message())
    }

    fn timed_out(operation: &'static str, path: &str) -> Self {
        let mut message = format!("The filesystem did not respond while trying to {operation}");
        if !path.is_empty() {
            message.push_str(": ");
            message.push_str(path);
        }
        Self::new(FsErrorCode::TimedOut, operation, path, message)
    }
}

impl fmt::Display for FsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(formatter)
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesystemCapabilities {
    pub write_entries: bool,
    pub copy_into: bool,
    pub move_into: bool,
    pub overwrite: bool,
}

impl FilesystemCapabilities {
    pub fn for_local_path(path: &std::path::Path) -> Self {
        #[cfg(target_os = "linux")]
        if crate::workers::copy_worker::is_mtp_path(path) {
            let inside_storage = path
                .parent()
                .is_some_and(crate::workers::copy_worker::is_mtp_path);
            return Self {
                write_entries: inside_storage,
                copy_into: inside_storage,
                move_into: false,
                overwrite: false,
            };
        }
        let _ = path;
        Self {
            write_entries: true,
            copy_into: true,
            move_into: true,
            overwrite: true,
        }
    }

    #[cfg(target_os = "linux")]
    pub const URI_ONLY: Self = Self {
        write_entries: false,
        copy_into: false,
        move_into: false,
        overwrite: false,
    };
}

pub async fn read<T: Send + 'static>(
    operation: &'static str,
    path: String,
    work: impl FnOnce(&str) -> Result<T, FsError> + Send + 'static,
) -> Result<T, FsError> {
    static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    read_with_timeout(&READS, operation, path, Duration::from_secs(20), work).await
}

pub(crate) async fn read_with_timeout<T: Send + 'static>(
    reads: &'static tokio::sync::Semaphore,
    operation: &'static str,
    path: String,
    timeout: Duration,
    work: impl FnOnce(&str) -> Result<T, FsError> + Send + 'static,
) -> Result<T, FsError> {
    // A timed-out syscall may still be blocked. Its permit stays with the worker.
    let permit = reads.try_acquire().map_err(|_| {
        FsError::new(
            FsErrorCode::Busy,
            operation,
            &path,
            "Filesystem reads are busy. Try again when they finish.",
        )
    })?;
    let worker_path = path.clone();
    let task = tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        work(&worker_path)
    });
    tokio::time::timeout(timeout, task)
        .await
        .map_err(|_| FsError::timed_out(operation, &path))?
        .map_err(|error| FsError::new(FsErrorCode::Io, operation, &path, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filesystem_errors_serialize_with_context() {
        let error = FsError::io("list folder", "/missing", io::ErrorKind::NotFound.into());
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["code"], "notFound");
        assert_eq!(value["operation"], "list folder");
        assert_eq!(value["path"], "/missing");
        assert!(value["message"].is_string());
    }

    #[test]
    fn blocked_read_returns_a_status_error_before_the_worker_finishes() {
        let (release, wait) = std::sync::mpsc::channel();
        static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let result = tauri::async_runtime::block_on(read_with_timeout(
            &READS,
            "list folder",
            "/blocked".into(),
            Duration::from_millis(10),
            move |_| {
                wait.recv().unwrap();
                Ok(())
            },
        ));
        assert_eq!(READS.available_permits(), 0);
        let local =
            tauri::async_runtime::block_on(read("list folder", "/local".into(), |_| Ok(42)));
        release.send(()).unwrap();
        assert_eq!(local.unwrap(), 42);
        let error = result.unwrap_err();
        assert_eq!(error.code, FsErrorCode::TimedOut);
        assert!(error.message.contains("/blocked"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn capability_contract_distinguishes_mtp_storage_from_uri_only_folders() {
        let root = gio::glib::user_runtime_dir().join("gvfs/mtp:host=phone");
        assert!(!FilesystemCapabilities::for_local_path(&root).copy_into);
        let storage = FilesystemCapabilities::for_local_path(&root.join("Internal storage"));
        assert!(storage.copy_into);
        assert!(!storage.move_into);
        assert!(!storage.overwrite);
        assert!(!FilesystemCapabilities::URI_ONLY.write_entries);
    }
}
