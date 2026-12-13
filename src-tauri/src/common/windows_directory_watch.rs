use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, WebviewWindow};
use windows_sys::Win32::Foundation::ERROR_IO_INCOMPLETE;
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, ReadDirectoryChangesW, FILE_ACTION_RENAMED_NEW_NAME,
    FILE_ACTION_RENAMED_OLD_NAME, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const POLL_INTERVAL: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_millis(150);
const CHANGE_QUIET_PERIOD: Duration = Duration::from_millis(300);
const MAX_CHANGE_DELAY: Duration = Duration::from_secs(1);

type Renames = Vec<(String, String)>;

struct Notification {
    directory: File,
    // The kernel requires stable addresses and a DWORD-aligned buffer until completion.
    buffer: Vec<u32>,
    request: Box<OVERLAPPED>,
    pending: bool,
    old_name: Option<String>,
    batch_started: Option<Instant>,
    batch_deadline: Option<Instant>,
    renames: Renames,
}

impl Notification {
    fn open(path: &str) -> Option<Self> {
        let directory = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED)
            .open(path)
            .ok()?;
        let mut notification = Self {
            directory,
            buffer: vec![0; 16 * 1024],
            request: Box::default(),
            pending: false,
            old_name: None,
            batch_started: None,
            batch_deadline: None,
            renames: Vec::new(),
        };
        notification.arm().ok()?;
        Some(notification)
    }

    fn arm(&mut self) -> io::Result<()> {
        *self.request = OVERLAPPED::default();
        let queued = unsafe {
            ReadDirectoryChangesW(
                self.directory.as_raw_handle(),
                self.buffer.as_mut_ptr().cast(),
                (self.buffer.len() * size_of::<u32>()) as u32,
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_ATTRIBUTES
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
                std::ptr::null_mut(),
                &raw mut *self.request,
                None,
            )
        };
        if queued == 0 {
            return Err(io::Error::last_os_error());
        }
        self.pending = true;
        Ok(())
    }

    fn changes(&mut self, path: &str, now: Instant) -> io::Result<Option<Renames>> {
        let mut length = 0;
        let finished = unsafe {
            GetOverlappedResult(
                self.directory.as_raw_handle(),
                &raw const *self.request,
                &mut length,
                0,
            )
        };
        if finished == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32) {
                return Ok(self.flush_batch(now));
            }
            self.pending = false;
            return Err(error);
        }
        self.pending = false;
        if length as usize > self.buffer.len() * size_of::<u32>() {
            return Err(io::Error::other("Invalid directory notification size"));
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), length as usize)
        };
        if bytes.is_empty() {
            self.old_name = None;
        }
        collect_renames(
            Path::new(path),
            bytes,
            &mut self.old_name,
            &mut self.renames,
        );
        self.arm()?;
        // An earlier write can trigger a listing that already reflects a later rename.
        // Give the rename records time to arrive before publishing that first change.
        let started = *self.batch_started.get_or_insert(now);
        self.batch_deadline = Some((now + CHANGE_QUIET_PERIOD).min(started + MAX_CHANGE_DELAY));
        Ok(self.flush_batch(now))
    }

    fn flush_batch(&mut self, now: Instant) -> Option<Renames> {
        if self.batch_deadline.is_none_or(|deadline| now < deadline) {
            return None;
        }
        self.batch_started = None;
        self.batch_deadline = None;
        self.old_name = None;
        Some(std::mem::take(&mut self.renames))
    }
}

impl Drop for Notification {
    fn drop(&mut self) {
        if self.pending {
            let mut length = 0;
            unsafe {
                CancelIoEx(self.directory.as_raw_handle(), &raw const *self.request);
                GetOverlappedResult(
                    self.directory.as_raw_handle(),
                    &raw const *self.request,
                    &mut length,
                    1,
                );
            }
        }
    }
}

fn collect_renames(
    parent: &Path,
    mut bytes: &[u8],
    old_name: &mut Option<String>,
    renames: &mut Renames,
) {
    while bytes.len() >= 12 && renames.len() < 64 {
        let value =
            |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let next = value(0) as usize;
        let action = value(4);
        let name_end = 12 + value(8) as usize;
        let Some(name) = bytes.get(12..name_end).filter(|name| name.len() % 2 == 0) else {
            break;
        };
        if next != 0 && (next < name_end || next >= bytes.len()) {
            break;
        }
        let previous = old_name.take();
        if matches!(
            action,
            FILE_ACTION_RENAMED_NEW_NAME | FILE_ACTION_RENAMED_OLD_NAME
        ) {
            let units: Vec<_> = name
                .chunks_exact(2)
                .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
                .collect();
            if let Ok(name) = String::from_utf16(&units) {
                if crate::validate_entry_name(&name).is_ok() {
                    let path = parent.join(name).to_string_lossy().into_owned();
                    if action == FILE_ACTION_RENAMED_OLD_NAME {
                        *old_name = Some(path);
                    } else if let Some(previous) = previous {
                        renames.push((previous, path));
                    }
                }
            }
        }
        if next == 0 {
            break;
        }
        bytes = &bytes[next..];
    }
}

enum Watch {
    Native(Notification),
    Poll(Instant),
}

impl Watch {
    fn open(path: &str) -> Self {
        // Network redirectors can accept registration without delivering notifications.
        if let Some(drive) = path
            .as_bytes()
            .first()
            .filter(|_| path.as_bytes().get(1) == Some(&b':'))
        {
            let root = [u16::from(*drive), u16::from(b':'), u16::from(b'\\'), 0];
            const DRIVE_REMOTE: u32 = 4;
            if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_REMOTE {
                if let Some(notification) = Notification::open(path) {
                    return Self::Native(notification);
                }
            }
        }
        Self::Poll(Instant::now() + POLL_INTERVAL)
    }

    fn changed(&mut self, path: &str, now: Instant) -> Option<Renames> {
        match self {
            Self::Native(notification) => match notification.changes(path, now) {
                Ok(changes) => changes,
                Err(_) => {
                    *self = Self::Poll(now + POLL_INTERVAL);
                    Some(Vec::new())
                }
            },
            Self::Poll(next) if now >= *next => {
                *next = now + POLL_INTERVAL;
                Some(Vec::new())
            }
            Self::Poll(_) => None,
        }
    }
}

#[derive(Clone, Serialize)]
struct DirectoryChange<'a> {
    path: &'a str,
    renames: Renames,
}

enum Request {
    Sync(
        WebviewWindow,
        Vec<String>,
        Option<tokio::sync::oneshot::Sender<()>>,
    ),
    Clear(String),
}

fn submit(request: Request) -> Result<(), String> {
    static WORKER: OnceLock<mpsc::Sender<Request>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (sender, requests) = mpsc::channel();
            std::thread::spawn(move || run(requests));
            sender
        })
        .send(request)
        .map_err(|error| error.to_string())
}

pub async fn sync(
    window: &WebviewWindow,
    paths: Vec<String>,
    before_read: bool,
) -> Result<(), String> {
    if !before_read {
        return submit(Request::Sync(window.clone(), paths, None));
    }
    let (ready, registration) = tokio::sync::oneshot::channel();
    submit(Request::Sync(window.clone(), paths, Some(ready)))?;
    // Slow registration can finish after the initial listing. The worker then requests a catch-up.
    let _ = tokio::time::timeout(Duration::from_millis(350), registration).await;
    Ok(())
}

pub fn clear(label: &str) -> Result<(), String> {
    submit(Request::Clear(label.to_owned()))
}

fn run(requests: mpsc::Receiver<Request>) {
    let mut subscriptions: HashMap<String, (WebviewWindow, HashMap<String, Watch>)> =
        HashMap::new();
    loop {
        match requests.recv_timeout(CHECK_INTERVAL) {
            Ok(first) => {
                let mut latest = HashMap::new();
                for request in std::iter::once(first).chain(requests.try_iter()) {
                    let label = match &request {
                        Request::Sync(window, ..) => window.label(),
                        Request::Clear(label) => label,
                    };
                    latest.insert(label.to_owned(), request);
                }
                for (label, request) in latest {
                    match request {
                        Request::Sync(window, paths, registration) => {
                            let (_, watches) = subscriptions
                                .entry(label)
                                .or_insert_with(|| (window.clone(), HashMap::new()));
                            let paths: HashSet<_> = paths.into_iter().collect();
                            watches.retain(|path, _| paths.contains(path));
                            let mut added = Vec::new();
                            for path in paths {
                                if !watches.contains_key(&path) {
                                    watches.insert(path.clone(), Watch::open(&path));
                                    added.push(path);
                                }
                            }
                            if !registration.is_some_and(|ready| ready.send(()).is_ok()) {
                                for path in added {
                                    let _ = window.emit_to(
                                        window.label(),
                                        "directory-changed",
                                        DirectoryChange {
                                            path: &path,
                                            renames: Vec::new(),
                                        },
                                    );
                                }
                            }
                        }
                        Request::Clear(_) => {
                            subscriptions.remove(&label);
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let now = Instant::now();
        for (window, watches) in subscriptions.values_mut() {
            for (path, watch) in watches {
                if let Some(renames) = watch.changed(path, now) {
                    let _ = window.emit_to(
                        window.label(),
                        "directory-changed",
                        DirectoryChange { path, renames },
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_adjacent_names_across_completions() {
        let record = |action: u32, name: &str| {
            let name: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut bytes = Vec::new();
            bytes.extend(0u32.to_le_bytes());
            bytes.extend(action.to_le_bytes());
            bytes.extend((name.len() as u32).to_le_bytes());
            bytes.extend(name);
            bytes
        };
        let parent = Path::new(r"C:\Watch");
        let mut old = None;
        let mut pairs = Vec::new();
        collect_renames(
            parent,
            &record(FILE_ACTION_RENAMED_OLD_NAME, "old.txt"),
            &mut old,
            &mut pairs,
        );
        assert!(pairs.is_empty());
        collect_renames(
            parent,
            &record(FILE_ACTION_RENAMED_NEW_NAME, "new.txt"),
            &mut old,
            &mut pairs,
        );
        assert_eq!(
            pairs,
            [(
                r"C:\Watch\old.txt".to_owned(),
                r"C:\Watch\new.txt".to_owned()
            )]
        );
        assert!(old.is_none());
    }

    #[test]
    fn native_notification_signals_for_a_new_file() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_str().unwrap();
        let notification = Notification::open(path).unwrap();
        let mut watch = Watch::Native(notification);
        assert!(watch.changed(path, Instant::now()).is_none());
        std::fs::write(directory.path().join("new.txt"), b"new")?;
        let deadline = Instant::now() + Duration::from_secs(3);
        while watch.changed(path, Instant::now()).is_none() {
            assert!(
                Instant::now() < deadline,
                "no native notification was delivered"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(matches!(watch, Watch::Native(_)));
        Ok(())
    }

    #[test]
    fn native_notification_pairs_a_rename() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_str().unwrap();
        let old = directory.path().join("Before.txt");
        let new = directory.path().join("After.txt");
        std::fs::write(&old, b"file")?;
        let mut notification = Notification::open(path).unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_secs(5);
        std::fs::write(directory.path().join("Unrelated.txt"), b"file")?;
        while notification.batch_deadline.is_none() {
            assert!(notification.changes(path, now)?.is_none());
            assert!(
                Instant::now() < deadline,
                "no write notification was delivered"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        std::fs::rename(&old, &new)?;
        while notification.renames.is_empty() {
            assert!(notification.changes(path, now)?.is_none());
            assert!(Instant::now() < deadline, "no paired rename was delivered");
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(
            notification.flush_batch(now + CHANGE_QUIET_PERIOD),
            Some(vec![(
                old.to_str().unwrap().to_owned(),
                new.to_str().unwrap().to_owned()
            )])
        );
        Ok(())
    }
}
