#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod common;
use common::filesystem::{self, FsError, FsErrorCode};
#[cfg(target_os = "linux")]
mod workers;
#[cfg(target_os = "linux")]
mod smb;

#[cfg(target_os = "linux")]
use workers::{delete_worker, device_worker, trash};
#[cfg(windows)]
#[path = "workers/windows_trash.rs"]
mod trash;
#[cfg(windows)]
#[path = "workers/windows_delete_worker.rs"]
mod delete_worker;

#[cfg(any(target_os = "linux", windows))]
#[path = "workers/delete_result.rs"]
mod delete_result;

#[cfg(any(target_os = "linux", windows))]
#[path = "workers/copy_result.rs"]
mod copy_result;
#[cfg(windows)]
#[path = "workers/windows_archive.rs"]
mod windows_archive;
#[cfg(windows)]
#[path = "workers/windows_paths.rs"]
mod windows_paths;
#[cfg(windows)]
#[path = "workers/windows_transfer.rs"]
mod windows_transfer;
#[cfg(windows)]
#[path = "workers/windows_replace.rs"]
mod windows_replace;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Url, WebviewWindow, WebviewWindowBuilder};

/**
 * Checks if the given URL is considered trusted for navigation.
 * In development mode, it also considers the development URL as trusted.
 *
 * # Arguments
 * * `url` - The URL to check.
 * * `dev_url` - The optional development URL to consider as trusted.
 *
 * # Returns
 * * `true` if the URL is trusted, `false` otherwise.
 */
fn is_trusted_navigation(url: &Url, dev_url: Option<&Url>) -> bool {
    is_trusted_navigation_for_mode(url, dev_url, cfg!(dev))
}

/**
 * Checks if the given URL is considered trusted for navigation for a specific mode.
 *
 * # Arguments
 * * `url` - The URL to check.
 * * `dev_url` - The optional development URL to consider as trusted.
 * * `development` - A boolean indicating if the application is in development mode.
 *
 * # Returns
 * * `true` if the URL is trusted, `false` otherwise.
 */
fn is_trusted_navigation_for_mode(url: &Url, dev_url: Option<&Url>, development: bool) -> bool {
    let packaged_origin = if cfg!(windows) {
        url.scheme() == "http" && url.host_str() == Some("tauri.localhost")
    } else {
        url.scheme() == "tauri" && url.host_str() == Some("localhost")
    };
    let dev_origin = development
        && dev_url.is_some_and(|configured| {
            configured.scheme() == "http"
                && matches!(
                    configured.host_str(),
                    Some("127.0.0.1" | "localhost" | "[::1]")
                )
                && configured.username().is_empty()
                && configured.password().is_none()
                && configured.path() == "/"
                && configured.query().is_none()
                && url.origin() == configured.origin()
        });
    (packaged_origin && url.port().is_none() || dev_origin)
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/renderer/index.html"
        && url.query().is_none()
}

/**
 * Validates if the caller window is trusted for executing commands.
 *
 * # Arguments
 * * `window` - The webview window to validate.
 *
 * # Returns
 * * `Ok(())` if the window is trusted, `Err` with an error message otherwise.
 */
fn validate_caller(window: &WebviewWindow) -> Result<(), String> {
    let url = window.url().map_err(|error| error.to_string())?;
    if window
        .try_state::<FileWindows>()
        .is_some_and(|windows| windows.get(window.label()).is_some())
        && is_trusted_navigation(&url, window.app_handle().config().build.dev_url.as_ref())
    {
        Ok(())
    } else {
        Err("Command denied for this window".to_owned())
    }
}

/**
 * Validates if the given path is a valid absolute local path.
 *
 * # Arguments
 * * `path` - The local path to validate.
 *
 * # Returns
 * * `Ok(())` if the path is valid, `Err` with an error message otherwise.
 */
fn validate_local_path(path: &str) -> Result<(), String> {
    if path.len() > 65_536 || path.contains('\0') || !Path::new(path).is_absolute() {
        return Err("Expected an absolute local path".to_owned());
    }
    Ok(())
}

#[derive(Debug)]
enum BrowseLocation<'a> {
    Local(&'a str),
    #[cfg(target_os = "linux")]
    Provider(Url),
}

fn parse_browse_location(path: &str) -> Result<BrowseLocation<'_>, String> {
    #[cfg(target_os = "linux")]
    if !Path::new(path).is_absolute() && path.contains("://") {
        return parse_network_location(path).map(BrowseLocation::Provider);
    }
    validate_filesystem_location(path)?;
    Ok(BrowseLocation::Local(path))
}

fn validate_filesystem_location(path: &str) -> Result<(), String> {
    validate_local_path(path)?;
    #[cfg(windows)]
    windows_paths::validate_filesystem_path(Path::new(path)).map_err(|error| error.to_string())?;
    Ok(())
}

fn validate_application_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 4096 || id.chars().any(char::is_control) {
        return Err("Invalid application identifier".to_owned());
    }
    Ok(())
}
/**
 * Validates if the given entry name is a valid single file or folder name.
 *
 * # Arguments
 * * `name` - The entry name to validate.
 *
 * # Returns
 * * `Ok(())` if the entry name is valid, `Err` with an error message otherwise.
 */
fn validate_entry_name(name: &str) -> Result<(), String> {
    let mut components = Path::new(name).components();
    if name.is_empty()
        || name.len() > 65_536
        || name.contains('\0')
        || !matches!(components.next(), Some(Component::Normal(value)) if value == std::ffi::OsStr::new(name))
        || components.next().is_some()
    {
        return Err("Expected a single file or folder name".to_owned());
    }
    #[cfg(windows)]
    {
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let serial_device = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|character| character.is_control() || "<>:\"/\\|?*".contains(character))
            || matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || serial_device
        {
            return Err("Invalid Windows file or folder name".to_owned());
        }
    }
    Ok(())
}

/**
 * Represents the collection of active delete jobs.
 */
#[derive(Default)]
struct DeleteJobs {
    next_id: AtomicU64,
    active: Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>>,
    close_requested: AtomicBool,
}

/**
 * Represents the collection of active copy jobs.
 */
#[derive(Default)]
struct CopyJobs {
    next_id: AtomicU64,
    active: Mutex<std::collections::HashMap<u64, Arc<AtomicBool>>>,
    close_requested: AtomicBool,
}

#[derive(Default)]
struct FileWindow {
    #[cfg(any(target_os = "linux", windows))]
    trash_history: Mutex<Vec<Vec<trash::Record>>>,
    copies: Arc<CopyJobs>,
    deletes: Arc<DeleteJobs>,
    searches: Arc<common::search::Searches>,
    folder_size: Mutex<FolderSizeScan>,
    previews: common::preview_worker::Requests,
    normal_size: Mutex<Option<WindowSize>>,
    #[cfg(target_os = "linux")]
    watch_request: Arc<AtomicU64>,
}

#[derive(Default)]
struct FileWindows {
    next_id: AtomicU64,
    windows: Mutex<HashMap<String, Arc<FileWindow>>>,
}

impl FileWindows {
    fn get(&self, label: &str) -> Option<Arc<FileWindow>> {
        self.windows.lock().unwrap().get(label).cloned()
    }
}

fn file_window(window: &WebviewWindow) -> Result<Arc<FileWindow>, String> {
    window
        .state::<FileWindows>()
        .get(window.label())
        .ok_or_else(|| "File manager window unavailable".to_owned())
}

/**
 * Methods for managing copy jobs.
 */
impl CopyJobs {
    fn cancel_before_close(&self) -> bool {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active.is_empty() {
            return false;
        }
        self.close_requested.store(true, Ordering::Release);
        for flag in active.values() {
            flag.store(true, Ordering::Release);
        }
        true
    }
}

/**
 * Methods for managing delete jobs.
 */
impl DeleteJobs {
    fn cancel_before_close(&self) -> bool {
        // Keep the window alive until the worker has reported its partial result.
        let active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active.is_empty() {
            return false;
        }
        self.close_requested.store(true, Ordering::Release);
        for flag in active.values() {
            flag.store(true, Ordering::Release);
        }
        true
    }
}

/**
 * Represents the different phases of a delete operation.
 */
#[cfg(any(target_os = "linux", windows))]
#[derive(Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum DeleteEvent {
    Scanning {
        count: usize,
    },
    Deleting {
        removed: usize,
        total: usize,
    },
    Finished {
        result: delete_result::DeleteResult,
    },
    Failed {
        message: String,
        cancelled: bool,
    },
}

#[cfg(any(target_os = "linux", windows))]
#[derive(Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum CopyEvent {
    Copying {
        count: usize,
        bytes: u64,
        #[serde(rename = "totalBytes")]
        total_bytes: Option<u64>,
        #[serde(rename = "totalEntries")]
        total_entries: Option<usize>,
    },
    #[cfg(target_os = "linux")]
    Finalizing {
        smb: bool,
    },
    Finished {
        result: copy_result::CopyResult,
        entries: Vec<common::libfs::FileEntry>,
        #[serde(rename = "entryFailures")]
        entry_failures: Vec<String>,
    },
    Failed {
        message: String,
        cancelled: bool,
    },
}

/**
 * Checks if the copy operation is supported on the current platform.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 *
 * # Returns
 * * `Ok(true)` if copy is supported, `Ok(false)` otherwise.
 * * `Err` with an error message if the caller is not trusted.
 */
#[tauri::command]
fn copy_supported(window: WebviewWindow) -> Result<bool, String> {
    validate_caller(&window)?;
    Ok(cfg!(any(target_os = "linux", windows)))
}

#[tauri::command]
fn zip_compression_supported(window: WebviewWindow) -> Result<bool, String> {
    validate_caller(&window)?;
    Ok(cfg!(windows))
}

/**
 * Starts a copy operation with the specified sources, destination, and options.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `queue` - The operation queue to manage concurrent operations.
 * * `jobs` - The shared state for copy jobs.
 * * `sources` - The list of source paths to copy.
 * * `destination` - The destination path for the copy operation.
 * * `overwrites` - Optional list of overwrite choices for conflicting files.
 * * `move_sources` - Optional flag indicating whether to move the sources instead of copying.
 * * `archive` - Optional archive operation that uses the same path reservations and progress channel.
 * * `progress` - The channel to report progress events.
 *
 * # Returns
 * * `Ok(id)` with the ID of the started copy job.
 * * `Err` with an error message if the operation could not be started.
 */
#[cfg(target_os = "linux")]
#[tauri::command]
async fn start_copy(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    sources: Vec<String>,
    destination: String,
    overwrites: Option<Vec<workers::copy_worker::CopyConflict>>,
    move_sources: Option<bool>,
    archive: Option<workers::archive_worker::ArchiveMode>,
    progress: Channel<CopyEvent>,
) -> Result<String, String> {
    validate_caller(&window)?;
    let jobs = &file_window(&window)?.copies;
    validate_local_path(&destination)?;
    if sources.is_empty() || sources.len() > 100_000 {
        return Err("Invalid copy selection".to_owned());
    }
    let mut unique = std::collections::HashSet::new();
    for source in &sources {
        validate_local_path(source)?;
        if !unique.insert(source) {
            return Err("Duplicate copy entry".to_owned());
        }
    }
    let overwrites = overwrites.unwrap_or_default();
    if archive.is_some()
        && (move_sources.unwrap_or(false)
            || overwrites.len() > 1
            || overwrites
                .first()
                .is_some_and(|choice| choice.source != sources[0]))
    {
        return Err("Invalid archive operation options".to_owned());
    }
    if overwrites.len() > sources.len() {
        return Err("Invalid copy conflict selection".to_owned());
    }
    let mut choices = std::collections::HashSet::new();
    for choice in &overwrites {
        validate_local_path(&choice.destination)?;
        if !unique.contains(&choice.source)
            || !choices.insert(&choice.source)
            || choice.expected.len() > 512
        {
            return Err("Invalid copy conflict choice".to_owned());
        }
    }
    let (permit, destinations) = {
        use common::operation_queue::PathAccess;
        let queue = queue.inner().clone();
        let renames: std::collections::HashMap<_, _> = overwrites
            .iter()
            .filter(|choice| choice.rename.is_some())
            .map(|choice| (choice.source.clone(), choice.clone()))
            .collect();
        let destination = destination.clone();
        let sources = sources.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let directory = Path::new(&destination);
            let destinations = if let Some(mode) = archive {
                let canonical = directory
                    .canonicalize()
                    .map_err(|error| error.to_string())?;
                vec![workers::archive_worker::destination(
                    mode, &sources, &canonical,
                )?]
            } else {
                let mut targets = workers::copy_worker::planned_destinations(&sources, directory)
                    .map_err(|error| error.to_string())?;
                for (source, target) in sources.iter().zip(&mut targets) {
                    if let Some(choice) = renames.get(source) {
                        *target = choice.target(target).map_err(|error| error.to_string())?;
                    }
                }
                if !renames.is_empty()
                    && targets
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        != targets.len()
                {
                    return Err("Two items have the same destination name".to_owned());
                }
                targets
            };
            let mut paths =
                vec![PathAccess::transfer_directory(directory).map_err(|error| error.to_string())?];
            for target in &destinations {
                let name = target.file_name().ok_or("Invalid transfer target")?;
                paths.push(
                    PathAccess::entry(&directory.join(name), true)
                        .map_err(|error| error.to_string())?,
                );
            }
            for source in sources {
                paths.push(
                    PathAccess::entry(Path::new(&source), move_sources.unwrap_or(false))
                        .map_err(|error| format!("{source}: {error}"))?,
                );
            }
            Ok::<_, String>((queue.try_start_paths(paths)?, destinations))
        })
        .await
        .map_err(|error| error.to_string())??
    };
    launch_copy_job(
        window,
        jobs,
        permit,
        destination.clone(),
        progress,
        move |flag, progress| {
            use workers::copy_worker::TransferProgress;
            let mut estimate = None;
            let (mut count, mut bytes) = (0, 0u64);
            let mut last_update = None::<std::time::Instant>;
            let result = if let Some(mode) = archive {
                let target = &destinations[0];
                match workers::archive_worker::run(
                    mode,
                    &sources,
                    target.parent().unwrap(),
                    target,
                    &overwrites,
                    flag,
                    |update| {
                        use workers::archive_worker::ArchiveProgress;
                        let event = match update {
                            ArchiveProgress::Processing([count, bytes, total_bytes, total_entries]) => {
                                CopyEvent::Copying {
                                    count: count as usize,
                                    bytes,
                                    total_bytes: Some(total_bytes),
                                    total_entries: Some(total_entries as usize),
                                }
                            }
                            ArchiveProgress::Finalizing { smb } => CopyEvent::Finalizing { smb },
                        };
                        if progress.send(event).is_err() {
                            flag.store(true, Ordering::Release);
                        }
                    },
                ) {
                    Ok(result) => result,
                    Err(message) => return Err(message),
                }
            } else {
                workers::copy_worker::transfer_with_progress(
                    &sources,
                    Path::new(&destination),
                    Some(&destinations),
                    &overwrites,
                    move_sources.unwrap_or(false),
                    flag,
                    |update| {
                        let previous_bytes = bytes;
                        match update {
                            TransferProgress::Estimate { bytes, entries } => {
                                estimate = Some((bytes, entries))
                            }
                            TransferProgress::Written(length) => {
                                bytes = bytes.saturating_add(length)
                            }
                            TransferProgress::Entry(entry) => {
                                debug_assert!(entry > 0);
                                count += 1;
                            }
                        }
                        let reached_estimate = estimate
                            .is_some_and(|(total, _)| previous_bytes < total && bytes >= total);
                        if reached_estimate
                            || last_update.is_none_or(|time| time.elapsed().as_millis() >= 100)
                        {
                            last_update = Some(std::time::Instant::now());
                            if progress
                                .send(CopyEvent::Copying {
                                    count,
                                    bytes,
                                    total_bytes: estimate.map(|value| value.0),
                                    total_entries: estimate.map(|value| value.1),
                                })
                                .is_err()
                            {
                                flag.store(true, Ordering::Release);
                            }
                        }
                    },
                )
            };
            Ok(result)
        },
    )
}

#[cfg(any(target_os = "linux", windows))]
fn launch_copy_job(
    window: WebviewWindow,
    jobs: &Arc<CopyJobs>,
    permit: common::operation_queue::OperationPermit,
    destination: String,
    progress: Channel<CopyEvent>,
    work: impl FnOnce(&AtomicBool, &Channel<CopyEvent>) -> Result<copy_result::CopyResult, String>
        + Send
        + 'static,
) -> Result<String, String> {
    let id = jobs.next_id.fetch_add(1, Ordering::Relaxed);
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut active = jobs
            .active
            .lock()
            .map_err(|_| "Copy state unavailable".to_owned())?;
        if jobs.close_requested.load(Ordering::Acquire) {
            return Err("The window is closing".to_owned());
        }
        active.insert(id, Arc::clone(&flag));
    }
    let jobs = Arc::clone(jobs);
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let result = match work(&flag, &progress) {
                Ok(result) => result,
                Err(message) => {
                    return CopyEvent::Failed {
                        message,
                        cancelled: flag.load(Ordering::Acquire),
                    }
                }
            };
            let mut entries = Vec::new();
            let mut entry_failures = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for changed in &result.changed_destinations {
                let Some(name) = changed.file_name() else {
                    continue;
                };
                if !seen.insert(name) {
                    continue;
                }
                let path = Path::new(&destination).join(name);
                match common::libfs::get_file(&path) {
                    Ok(entry) => entries.push(entry),
                    Err(_) => entry_failures.push(path.to_string_lossy().into_owned()),
                }
            }
            CopyEvent::Finished {
                result,
                entries,
                entry_failures,
            }
        }));
        let close_window = {
            let mut active = jobs
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            active.remove(&id);
            active.is_empty() && jobs.close_requested.load(Ordering::Acquire)
        };
        drop(permit);
        let event = outcome.unwrap_or_else(|_| CopyEvent::Failed {
            message: "Copy task failed unexpectedly".to_owned(),
            cancelled: false,
        });
        let _ = progress.send(event);
        if close_window {
            let _ = window.close();
        }
    });
    Ok(id.to_string())
}

#[cfg(windows)]
#[tauri::command]
fn start_copy(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    sources: Vec<String>,
    destination: String,
    overwrites: Option<Vec<copy_result::CopyConflict>>,
    move_sources: Option<bool>,
    archive: Option<String>,
    progress: Channel<CopyEvent>,
) -> Result<String, String> {
    validate_caller(&window)?;
    let jobs = &file_window(&window)?.copies;
    let moving = move_sources.unwrap_or(false);
    if !matches!(archive.as_deref(), None | Some("compress" | "compress-tar-gz" | "compress-tar-xz" | "extract"))
        || (archive.is_some() && moving)
        || (archive.as_deref() == Some("extract") && sources.len() != 1)
        || (archive.as_deref() == Some("extract") && overwrites.as_ref().is_some_and(|choices| !choices.is_empty()))
    {
        return Err(
            "This Windows operation does not support the selected format or overwrite".to_owned(),
        );
    }
    validate_local_path(&destination)?;
    if sources.is_empty() || sources.len() > 100_000 {
        return Err("Invalid file selection".to_owned());
    }
    for source in &sources {
        validate_local_path(source)?;
    }
    let permit = queue.try_start()?;
    launch_copy_job(
        window,
        jobs,
        permit,
        destination.clone(),
        progress,
        move |flag, progress| {
            let report = |count, bytes, total_bytes, total_entries| {
                if progress
                    .send(CopyEvent::Copying {
                        count,
                        bytes,
                        total_bytes,
                        total_entries: Some(total_entries),
                    })
                    .is_err()
                {
                    flag.store(true, Ordering::Release);
                }
            };
            let directory = Path::new(&destination);
            if archive.is_none() {
                return windows_transfer::run(&sources, directory, overwrites.as_deref().unwrap_or(&[]), moving, flag, |count, bytes| {
                    report(count, bytes, None, sources.len());
                })
                .map_err(|error| error.to_string());
            }
            let archive_progress = |count, bytes, total_bytes, total_entries| {
                report(count, bytes, Some(total_bytes), total_entries)
            };
            let target = match archive.as_deref() {
                Some("extract") => {
                    let source = Path::new(&sources[0]);
                    if source.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")) {
                        windows_archive::extract(source, directory, flag, archive_progress)
                    } else {
                        windows_archive::extract_other(source, directory, flag, archive_progress)
                    }
                }
                Some(kind) => return windows_archive::compress_with_recovery(
                    &sources, directory, kind, overwrites.as_deref().unwrap_or(&[]), flag, archive_progress
                ).map_err(|error| error.to_string()),
                None => unreachable!("regular transfers are handled above"),
            }.map_err(|error| error.to_string())?;
            Ok(copy_result::CopyResult {
                completed: vec![target.to_string_lossy().into_owned()],
                changed_destinations: vec![target],
                ..Default::default()
            })
        },
    )
}

#[cfg(not(any(target_os = "linux", windows)))]
#[tauri::command]
fn start_copy(window: WebviewWindow) -> Result<String, String> {
    validate_caller(&window)?;
    Err("Safe copy is not available on this platform".to_owned())
}

/**
 * Cancels an ongoing copy operation.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `jobs` - The state containing active copy jobs.
 * * `id` - The ID of the copy operation to cancel.
 *
 * # Returns
 * * `Ok(())` if the operation was successfully cancelled or not found.
 * * `Err` with an error message if the caller is not trusted or the state is unavailable.
 */
#[tauri::command]
fn cancel_copy(
    window: WebviewWindow,
    id: String,
) -> Result<(), String> {
    validate_caller(&window)?;
    let jobs = &file_window(&window)?.copies;
    let id = id
        .parse::<u64>()
        .map_err(|_| "Invalid copy operation".to_owned())?;
    let active = jobs
        .active
        .lock()
        .map_err(|_| "Copy state unavailable".to_owned())?;
    if let Some(flag) = active.get(&id) {
        flag.store(true, Ordering::Release);
    }
    Ok(())
}

/**
 * Checks if the delete operation is supported on the current platform.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 *
 * # Returns
 * * `Ok(true)` if delete is supported, `Ok(false)` otherwise.
 * * `Err` with an error message if the caller is not trusted.
 */
#[tauri::command]
async fn delete_supported(window: WebviewWindow) -> Result<bool, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(delete_worker::supported)
            .await
            .map_err(|error| format!("Could not check delete support: {error}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(cfg!(windows))
    }
}

/**
 * Starts a delete operation.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `queue` - The operation queue to manage concurrent operations.
 * * `jobs` - The state containing active delete jobs.
 * * `parent` - The parent directory containing the entries to delete.
 * * `names` - The list of entry names to delete.
 * * `progress` - The channel to send delete progress events.
 *
 * # Returns
 * * `Ok(id)` with the ID of the delete operation if successfully started.
 * * `Err` with an error message if the operation could not be started.
 */
#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
async fn start_delete(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    parent: String,
    names: Vec<String>,
    progress: Channel<DeleteEvent>,
) -> Result<String, String> {
    validate_caller(&window)?;
    let jobs = &file_window(&window)?.deletes;
    validate_local_path(&parent)?;
    if names.is_empty() || names.len() > 100_000 {
        return Err("Invalid delete selection".to_owned());
    }
    let mut unique = std::collections::HashSet::new();
    for name in &names {
        validate_entry_name(name)?;
        if !unique.insert(name) {
            return Err("Duplicate delete entry".to_owned());
        }
    }
    #[cfg(target_os = "linux")]
    let permit = {
        use common::operation_queue::PathAccess;
        let queue = queue.inner().clone();
        let parent = parent.clone();
        let names = names.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let paths = names
                .iter()
                .map(|name| {
                    PathAccess::entry(&Path::new(&parent).join(name), true)
                        .map_err(|error| format!("{name}: {error}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            queue.try_start_paths(paths)
        })
        .await
        .map_err(|error| error.to_string())??
    };
    #[cfg(windows)]
    let permit = queue.try_start()?;
    let id = jobs.next_id.fetch_add(1, Ordering::Relaxed);
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut active = jobs
            .active
            .lock()
            .map_err(|_| "Delete state unavailable".to_owned())?;
        if jobs.close_requested.load(Ordering::Acquire) {
            return Err("The window is closing".to_owned());
        }
        active.insert(id, Arc::clone(&flag));
    }
    let jobs = Arc::clone(jobs);
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if progress.send(DeleteEvent::Scanning { count: 0 }).is_err() {
                flag.store(true, Ordering::Release);
            }
            let plan = delete_worker::scan(Path::new(&parent), &names, &flag, |count| {
                if count % 64 == 0 && progress.send(DeleteEvent::Scanning { count }).is_err() {
                    flag.store(true, Ordering::Release);
                }
            });
            match plan {
                Ok(plan) => {
                    if progress
                        .send(DeleteEvent::Deleting {
                            removed: 0,
                            total: plan.total(),
                        })
                        .is_err()
                    {
                        flag.store(true, Ordering::Release);
                    }
                    let result = plan.execute(&flag, |removed, total| {
                        if (removed == 1 || removed % 64 == 0 || removed == total)
                            && progress
                                .send(DeleteEvent::Deleting { removed, total })
                                .is_err()
                        {
                            flag.store(true, Ordering::Release);
                        }
                    });
                    DeleteEvent::Finished { result }
                }
                Err(error) => DeleteEvent::Failed {
                    cancelled: error.kind() == std::io::ErrorKind::Interrupted
                        && flag.load(Ordering::Acquire),
                    message: error.to_string(),
                },
            }
        }));
        let close_window = {
            let mut active = jobs
                .active
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            active.remove(&id);
            active.is_empty() && jobs.close_requested.load(Ordering::Acquire)
        };
        drop(permit);
        let event = outcome.unwrap_or_else(|_| DeleteEvent::Failed {
            message: "Delete task failed unexpectedly".to_owned(),
            cancelled: false,
        });
        let _ = progress.send(event);
        if close_window {
            let _ = window.close();
        }
    });
    Ok(id.to_string())
}

#[cfg(not(any(target_os = "linux", windows)))]
#[tauri::command]
fn start_delete(window: WebviewWindow) -> Result<String, String> {
    validate_caller(&window)?;
    Err("Safe delete is not available on this platform".to_owned())
}

/**
 * Cancels an ongoing delete operation.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `jobs` - The state containing active delete jobs.
 * * `id` - The ID of the delete operation to cancel.
 *
 * # Returns
 * * `Ok(())` if the operation was successfully cancelled or not found.
 * * `Err` with an error message if the caller is not trusted or the state is unavailable.
 */
#[tauri::command]
fn cancel_delete(
    window: WebviewWindow,
    id: String,
) -> Result<(), String> {
    validate_caller(&window)?;
    let jobs = &file_window(&window)?.deletes;
    let id = id
        .parse::<u64>()
        .map_err(|_| "Invalid delete operation".to_owned())?;
    let active = jobs
        .active
        .lock()
        .map_err(|_| "Delete state unavailable".to_owned())?;
    if let Some(flag) = active.get(&id) {
        flag.store(true, Ordering::Release);
    }
    Ok(())
}

#[derive(Serialize)]
struct EntryChange {
    path: String,
    entry: Option<common::libfs::FileEntry>,
}

/**
 * Creates a new folder at the specified parent directory.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `queue` - The operation queue to manage concurrent operations.
 * * `parent` - The parent directory where the new folder will be created.
 *
 * # Returns
 * * The path and available metadata of the newly created folder if successful.
 * * `Err` with an error message if the operation could not be completed.
 */
#[tauri::command]
async fn create_folder(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    parent: String,
) -> Result<EntryChange, FsError> {
    const OPERATION: &str = "create folder";
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, &parent, error))?;
    validate_filesystem_location(&parent)
        .map_err(|error| FsError::new(FsErrorCode::InvalidInput, OPERATION, &parent, error))?;
    let permit = queue.try_start()
        .map_err(|error| FsError::new(FsErrorCode::Busy, OPERATION, &parent, error))?;
    let target = parent.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let path = common::libfs::mkdir(Path::new(&parent))
            .map_err(|error| FsError::io(OPERATION, &parent, error))?;
        Ok(EntryChange {
            path: path.to_string_lossy().into_owned(),
            entry: common::libfs::get_file(&path).ok(),
        })
    })
    .await
    .map_err(|error| FsError::new(FsErrorCode::Io, OPERATION, &target, error.to_string()))?
}

#[derive(Serialize)]
struct DocumentTemplates {
    folder: String,
    names: Vec<String>,
}

#[tauri::command]
async fn list_document_templates(window: WebviewWindow) -> Result<DocumentTemplates, String> {
    validate_caller(&window)?;
    let folder = document_templates_folder()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut names = Vec::new();
        if cfg!(any(target_os = "linux", windows)) {
            match std::fs::read_dir(&folder) {
                Ok(entries) => {
                    for entry in entries.take(500).flatten() {
                        if let Ok(name) = entry.file_name().into_string() {
                            if entry.file_type().is_ok_and(|kind| kind.is_file())
                                && validate_entry_name(&name).is_ok()
                            {
                                names.push(name);
                            }
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        names.sort();
        Ok(DocumentTemplates {
            folder: folder.to_string_lossy().into_owned(),
            names,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn document_templates_folder() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let home = configured_home_directory().map(PathBuf::from);
    #[cfg(not(windows))]
    let home = dirs::home_dir();
    home.map(|path| path.join("Templates"))
        .ok_or_else(|| "Home folder unavailable".to_owned())
}

#[tauri::command]
async fn create_document(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    parent: String,
    name: String,
) -> Result<EntryChange, String> {
    validate_caller(&window)?;
    validate_local_path(&parent)?;
    validate_entry_name(&name)?;
    #[cfg(any(target_os = "linux", windows))]
    {
        let queue = queue.inner().clone();
        tauri::async_runtime::spawn_blocking(move || {
            #[cfg(target_os = "linux")]
            use common::operation_queue::PathAccess;
            let templates = document_templates_folder()?;
            let source = templates.join(&name);
            if !std::fs::symlink_metadata(&source).is_ok_and(|metadata| metadata.is_file()) {
                return Err("Template is no longer a regular file".to_owned());
            }
            let directory = Path::new(&parent)
                .canonicalize()
                .map_err(|error| error.to_string())?;
            let mut target = directory.join(&name);
            for index in 1..=100 {
                match std::fs::symlink_metadata(&target) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                    Err(error) => return Err(error.to_string()),
                    Ok(_) if index == 100 => return Err("No available document name".into()),
                    Ok(_) => {
                        let original = Path::new(&name);
                        let stem = original.file_stem().unwrap_or_default();
                        let mut duplicate = stem.to_os_string();
                        duplicate.push(format!(" (Copy {index})"));
                        if let Some(extension) = original.extension() {
                            duplicate.push(".");
                            duplicate.push(extension);
                        }
                        target.set_file_name(duplicate);
                    }
                }
            }
            #[cfg(windows)]
            {
                let _permit = queue.try_start()?;
                let cancelled = AtomicBool::new(false);
                let _source = windows_paths::hold_directory(&templates, &cancelled)
                    .map_err(|error| error.to_string())?;
                let _destination = windows_paths::hold_directory(&directory, &cancelled)
                    .map_err(|error| error.to_string())?;
                windows_transfer::copy_file(&source, &target, &cancelled, |_| {})
                    .map_err(|error| error.to_string())?;
            }
            #[cfg(target_os = "linux")]
            {
                let access = [
                    PathAccess::entry(&source, false),
                    PathAccess::entry(&target, true),
                    PathAccess::transfer_directory(&directory),
                ]
                .into_iter()
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(|error| error.to_string())?;
                let _permit = queue.try_start_paths(access)?;
                let source = source.to_str().ok_or("Unsupported template path")?.to_owned();
                let result = workers::copy_worker::transfer_with_progress(
                    &[source],
                    &directory,
                    Some(&[target.clone()]),
                    &[],
                    false,
                    &AtomicBool::new(false),
                    |_| {},
                );
                if let Some(failure) = result.failures.first() {
                    return Err(failure.message.clone());
                }
                if !result.conflicts.is_empty() || result.completed.is_empty() {
                    return Err("The document name is no longer available. Try again.".into());
                }
            }
            let path = Path::new(&parent).join(target.file_name().unwrap());
            Ok(EntryChange {
                path: path.to_string_lossy().into_owned(),
                entry: common::libfs::get_file(&path).ok(),
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = queue;
        Err("Document templates are currently available on Linux".into())
    }
}

/**
 * Renames an entry within the specified parent directory.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `queue` - The operation queue to manage concurrent operations.
 * * `parent` - The parent directory containing the entry to rename.
 * * `source_name` - The current name of the entry.
 * * `new_name` - The new name for the entry.
 *
 * # Returns
 * * The path and available metadata of the renamed entry if successful.
 * * `Err` with an error message if the operation could not be completed.
 */
#[tauri::command]
async fn rename_entry(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    parent: String,
    source_name: String,
    new_name: String,
) -> Result<EntryChange, FsError> {
    const OPERATION: &str = "rename entry";
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, &parent, error))?;
    validate_filesystem_location(&parent)
        .and_then(|()| validate_entry_name(&source_name))
        .and_then(|()| validate_entry_name(&new_name))
        .map_err(|error| FsError::new(FsErrorCode::InvalidInput, OPERATION, &parent, error))?;
    let target = parent.clone();
    let queue = queue.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let source = Path::new(&parent).join(&source_name);
        let destination = Path::new(&parent).join(&new_name);
        let _permit = queue.try_start_rename(&source, &destination)
            .map_err(|error| FsError::new(FsErrorCode::Busy, OPERATION, &parent, error))?;
        if source == destination {
            std::fs::symlink_metadata(&source)
                .map_err(|error| FsError::io("inspect entry", &source.to_string_lossy(), error))?;
        } else {
            common::libfs::rename_noreplace(&source, &destination)
                .map_err(|error| FsError::io(OPERATION, &destination.to_string_lossy(), error))?;
        }
        Ok(EntryChange {
            path: destination.to_string_lossy().into_owned(),
            entry: common::libfs::get_file(&destination).ok(),
        })
    })
    .await
    .map_err(|error| FsError::new(FsErrorCode::Io, OPERATION, &target, error.to_string()))?
}

#[cfg(windows)]
#[tauri::command]
async fn edit_windows_permissions(window: WebviewWindow, path: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    tauri::async_runtime::spawn_blocking(move || {
        common::windows_shell::edit_permissions(owner, Path::new(&path))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn entry_properties(
    window: WebviewWindow,
    path: String,
) -> Result<EntryProperties, FsError> {
    const OPERATION: &str = "read properties";
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, &path, error))?;
    validate_filesystem_location(&path)
        .map_err(|error| FsError::new(FsErrorCode::InvalidInput, OPERATION, &path, error))?;
    filesystem::read(OPERATION, path, |path| {
        let local = Path::new(path);
        let entry = common::libfs::get_file(local)
            .map_err(|error| FsError::io(OPERATION, path, error))?;
        Ok(EntryProperties {
            entry,
            #[cfg(windows)]
            windows_access: common::file_metadata::windows_access(local),
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryProperties {
    #[serde(flatten)]
    entry: common::libfs::FileEntry,
    #[cfg(windows)]
    windows_access: common::file_metadata::WindowsAccess,
}

#[tauri::command]
async fn folder_contents(
    window: WebviewWindow,
    path: String,
) -> Result<common::libfs::FolderContents, FsError> {
    const OPERATION: &str = "count folder contents";
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, &path, error))?;
    validate_filesystem_location(&path)
        .map_err(|error| FsError::new(FsErrorCode::InvalidInput, OPERATION, &path, error))?;
    filesystem::read(OPERATION, path, |path| {
        common::libfs::folder_contents(Path::new(path))
            .map_err(|error| FsError::io(OPERATION, path, error))
    })
    .await
}

#[tauri::command]
async fn set_entry_executable(
    window: WebviewWindow,
    path: String,
    executable: bool,
) -> Result<common::libfs::FileEntry, String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;
    #[cfg(unix)]
    return tauri::async_runtime::spawn_blocking(move || {
        common::libfs::set_entry_executable(Path::new(&path), executable)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?;

    #[cfg(not(unix))]
    {
        let _ = executable;
        Err("Changing executable permissions is unavailable on this platform.".into())
    }
}

#[derive(Default)]
struct FolderSizeScan {
    active: Option<(u64, Arc<AtomicBool>)>,
    last_cancelled: Option<u64>,
}

#[tauri::command]
fn cancel_folder_size(window: WebviewWindow, id: u64) -> Result<(), String> {
    validate_caller(&window)?;
    let state = file_window(&window)?;
    let mut scan = state.folder_size.lock().unwrap();
    scan.last_cancelled = Some(id);
    if let Some((active, flag)) = &scan.active {
        if *active == id {
            flag.store(true, Ordering::Release);
        }
    }
    Ok(())
}

#[tauri::command]
async fn folder_size(window: WebviewWindow, path: String, id: u64) -> Result<u64, String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;
    let state = file_window(&window)?;
    let cancelled = {
        let mut scan = state.folder_size.lock().unwrap();
        if scan.active.is_some() {
            return Err("Another folder size calculation is in progress".into());
        }
        let cancelled = Arc::new(AtomicBool::new(scan.last_cancelled == Some(id)));
        scan.active = Some((id, cancelled.clone()));
        cancelled
    };
    let result = tauri::async_runtime::spawn_blocking(move || {
        common::libfs::folder_size(Path::new(&path), &cancelled)
            .map_err(|error| format!("Could not calculate folder size: {error}"))
    })
    .await;
    state.folder_size.lock().unwrap().active = None;
    result.map_err(|error| format!("Folder size task failed: {error}"))?
}

#[tauri::command]
async fn image_preview(
    window: WebviewWindow,
    path: String,
    id: u64,
) -> Result<Option<String>, String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;
    file_window(&window)?
        .previews
        .run(id, &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_image_preview(window: WebviewWindow, id: u64) -> Result<(), String> {
    validate_caller(&window)?;
    file_window(&window)?.previews.cancel(id);
    Ok(())
}

#[derive(Serialize)]
struct UserPlace {
    name: &'static str,
    path: String,
}

/**
 * Retrieves the system file icon for the specified content type and directory status.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `content_type` - The MIME type of the file.
 * * `is_directory` - Whether the entry is a directory.
 * * `extension` - Optional file extension for Windows Shell associations.
 * * `folder_icon` - Optional themed special-directory icon on Linux.
 *
 * # Returns
 * * `Ok(Some(icon))` with the icon if available.
 * * `Ok(None)` if the icon could not be retrieved.
 * * `Err` with an error message if the caller is not trusted or an error occurred.
 */
#[tauri::command]
async fn system_file_icon(
    window: WebviewWindow,
    content_type: String,
    is_directory: bool,
    extension: Option<String>,
    folder_icon: Option<String>,
) -> Result<Option<String>, String> {
    validate_caller(&window)?;
    #[cfg(not(target_os = "linux"))]
    let _ = folder_icon;
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = extension;
    #[cfg(any(target_os = "linux", windows))]
    if !common::icon_manager::valid_content_type(&content_type) {
        return Err("Invalid content type".to_owned());
    }
    #[cfg(target_os = "linux")]
    {
        let content_type = if !is_directory && content_type == "application/octet-stream" {
            common::icon_manager::content_type_for_extension(extension.as_deref())
                .unwrap_or(content_type)
        } else {
            content_type
        };
        let Some(permit) = common::icon_manager::IconPermit::acquire() else {
            return Ok(None);
        };
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        window
            .run_on_main_thread(move || {
                common::icon_manager::request_icon(
                    content_type,
                    is_directory,
                    folder_icon,
                    sender,
                    permit,
                );
            })
            .map_err(|error| error.to_string())?;
        tauri::async_runtime::spawn_blocking(move || {
            receiver
                .recv_timeout(std::time::Duration::from_secs(3))
                .ok()
                .flatten()
        })
        .await
        .map_err(|error| format!("Icon lookup failed: {error}"))
    }
    #[cfg(windows)]
    {
        let Some(permit) = common::icon_manager::IconPermit::acquire() else {
            return Ok(None);
        };
        let task = tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            common::windows_icon::load(extension.as_deref().unwrap_or(""), is_directory)
        });
        task.await.map_err(|error| format!("Icon lookup failed: {error}"))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (content_type, is_directory);
        Ok(None)
    }
}

/// Lists devices already reported by the operating system.
#[tauri::command]
async fn list_devices(window: WebviewWindow) -> Result<Vec<common::devices::Device>, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        window
            .run_on_main_thread(move || {
                let snapshot = common::devices::snapshot();
                device_worker::post(move || {
                    let _ = sender.send(Ok(common::devices::discover(snapshot)));
                });
            })
            .map_err(|error| error.to_string())?;
        tauri::async_runtime::spawn_blocking(move || {
            common::devices::wait_for_discovery(receiver, std::time::Duration::from_secs(3))
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        tauri::async_runtime::spawn_blocking(common::devices::discover)
            .await
            .map_err(|error| error.to_string())?
    }
}

#[tauri::command]
async fn device_disk_space(
    window: WebviewWindow,
    path: String,
) -> Result<common::devices::DiskSpace, String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;

    #[cfg(any(target_os = "linux", windows))]
    {
        use common::{devices, operation_queue::OperationQueue};
        let is_home = configured_home_directory().as_deref() == Some(path.as_str());
        static PROBES: std::sync::LazyLock<[OperationQueue; 4]> =
            std::sync::LazyLock::new(|| std::array::from_fn(|_| OperationQueue::default()));
        let permit = PROBES
            .iter()
            .find_map(|slot| slot.try_start().ok())
            .ok_or_else(|| "Disk space probes are busy.".to_owned())?;
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);

        #[cfg(target_os = "linux")]
        let cancellable = {
            let cancellable = gio::Cancellable::new();
            let worker_cancel = cancellable.clone();
            let local = is_home || path == "/";
            let probe = move |mounts: Vec<devices::MountFiles>| {
                // Keep slow capacity queries independent of each other and the device loop.
                tauri::async_runtime::spawn_blocking(move || {
                    let result = devices::filesystem_uri(&path, is_home, &mounts)
                        .and_then(|uri| devices::disk_space(&uri, &worker_cancel));
                    drop(permit);
                    let _ = sender.send(result);
                });
            };
            if local {
                probe(Vec::new());
            } else {
                window.run_on_main_thread(move || probe(devices::mount_files()))
                    .map_err(|error| error.to_string())?;
            }
            cancellable
        };

        #[cfg(windows)]
        tauri::async_runtime::spawn_blocking(move || {
            let result = devices::disk_space(&path, is_home);
            drop(permit);
            let _ = sender.send(result);
        });

        tauri::async_runtime::spawn_blocking(move || {
            devices::wait_for_disk_space(receiver, std::time::Duration::from_secs(3), || {
                #[cfg(target_os = "linux")]
                {
                    use gio::prelude::CancellableExt;
                    cancellable.cancel();
                }
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Disk space probes are unavailable on this platform.".to_owned())
}

#[cfg(target_os = "linux")]
async fn run_device_operation<T: Send + 'static>(
    window: WebviewWindow,
    operation: impl FnOnce(
            gtk::ApplicationWindow,
            tauri::async_runtime::Sender<Result<T, String>>,
            common::operation_queue::OperationPermit,
        ) + Send
        + 'static,
) -> Result<T, String> {
    device_worker::run(move |sender, permit| {
        device_worker::with_parent(window, sender, move |parent, sender| {
            operation(parent, sender, permit)
        });
    })
    .await
}

#[tauri::command]
fn system_color_scheme(window: WebviewWindow) -> Result<Option<&'static str>, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        Ok(common::system_theme::preference())
    }
    #[cfg(not(target_os = "linux"))]
    Ok(None)
}

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
async fn trash_action(
    window: WebviewWindow,
    queue: State<'_, common::operation_queue::OperationQueue>,
    paths: Vec<String>,
    undo: bool,
) -> Result<trash::Outcome, String> {
    validate_caller(&window)?;
    let state = file_window(&window)?;
    if paths.len() > 100_000 || undo != paths.is_empty() {
        return Err("Invalid Trash selection".into());
    }
    for path in &paths {
        validate_local_path(path)?;
        #[cfg(windows)]
        if path.ends_with('\\') || path.ends_with("\\.") {
            return Err("Invalid Recycle Bin path".into());
        }
        if path.ends_with("/.")
            || path.ends_with('/')
            || Path::new(path)
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err("Invalid Trash path".into());
        }
    }
    let permit = queue.try_start()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        trash::run(paths, &mut state.trash_history.lock().unwrap())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn recover_interrupted_deletes(window: WebviewWindow) -> Result<Vec<String>, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    if window.label() == "main" {
        return tauri::async_runtime::spawn_blocking(delete_worker::recovery::recover)
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string());
    }
    Ok(Vec::new())
}

#[tauri::command]
async fn mount_device(window: WebviewWindow, id: String) -> Result<String, String> {
    validate_caller(&window)?;
    validate_device_id(&id)?;
    #[cfg(target_os = "linux")]
    {
        let path = run_device_operation(window, move |parent, sender, permit| {
            common::devices::mount_device(&id, &parent, move |result| {
                let _permit = permit;
                let _ = sender.try_send(result);
            });
        })
        .await?;
        validate_local_path(&path)?;
        Ok(path)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("Mounting devices from Tauri is currently available on Linux.".to_owned())
    }
}

fn validate_device_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 8192 || id.contains('\0') {
        return Err("Invalid device identity.".to_owned());
    }
    Ok(())
}

#[tauri::command]
async fn eject_device(window: WebviewWindow, id: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_device_id(&id)?;
    #[cfg(target_os = "linux")]
    {
        run_device_operation(window, move |parent, sender, permit| {
            common::devices::eject_device(&id, &parent, move |result| {
                let _permit = permit;
                let _ = sender.try_send(result);
            });
        })
        .await
    }
    #[cfg(not(target_os = "linux"))]
    Err("Ejecting devices from Tauri is currently available on Linux.".to_owned())
}

#[tauri::command]
async fn format_device(window: WebviewWindow, id: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_device_id(&id)?;
    #[cfg(target_os = "linux")]
    {
        run_device_operation(window, move |_, sender, permit| {
            let candidate = common::devices::formatter_candidate(&id);
            device_worker::post(move || {
                let result = candidate.and_then(common::devices::open_device_formatter);
                drop(permit);
                let _ = sender.try_send(result);
            });
        })
        .await
    }
    #[cfg(not(target_os = "linux"))]
    Err("Device formatting is unavailable on this platform.".to_owned())
}

#[tauri::command]
async fn unmount_device(window: WebviewWindow, id: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_device_id(&id)?;
    #[cfg(target_os = "linux")]
    {
        run_device_operation(window, move |parent, sender, permit| {
            common::devices::unmount_device(&id, &parent, move |result| {
                let _permit = permit;
                let _ = sender.try_send(result);
            });
        })
        .await
    }
    #[cfg(windows)]
    {
        let uri = parse_network_location(&id)?;
        tauri::async_runtime::spawn_blocking(move || common::windows_network::disconnect(&uri))
            .await
            .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err("Unmounting devices from Tauri is currently available on Linux.".to_owned())
    }
}

#[tauri::command]
async fn user_places(window: WebviewWindow) -> Result<Vec<UserPlace>, String> {
    validate_caller(&window)?;
    tauri::async_runtime::spawn_blocking(|| {
        [
            ("Documents", dirs::document_dir()),
            ("Downloads", dirs::download_dir()),
            ("Music", dirs::audio_dir()),
            ("Pictures", dirs::picture_dir()),
            ("Videos", dirs::video_dir()),
        ]
        .into_iter()
        .filter_map(|(name, path)| {
            path.map(|path| UserPlace {
                name,
                path: path.to_string_lossy().into_owned(),
            })
        })
        .collect()
    })
    .await
    .map_err(|error| format!("Could not load user folders: {error}"))
}

/**
 * Retrieves the home directory of the current user.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 *
 * # Returns
 * * `Ok(path)` with the path of the home directory if available.
 * * `Err` with an error message if the caller is not trusted or the home directory could not be determined.
 */
#[tauri::command]
fn home_directory(window: WebviewWindow) -> Result<String, String> {
    validate_caller(&window)?;
    configured_home_directory().ok_or_else(|| "Could not determine the home directory".to_owned())
}

fn configured_home_directory() -> Option<String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|path| path.to_string_lossy().into_owned())
}

/**
 * Lists the contents of a directory.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `path` - The path of the directory to list.
 *
 * # Returns
 * * `Ok(directory_listing)` with the contents of the directory if available.
 * * `Err` with an error message if the caller is not trusted, the path is invalid, or an error occurred.
 */
#[tauri::command]
async fn watch_directories(
    window: WebviewWindow,
    paths: Vec<String>,
    before_read: Option<bool>,
) -> Result<(), String> {
    validate_caller(&window)?;
    if paths.len() > 100 {
        return Err("Too many folders to watch".to_owned());
    }
    for path in &paths {
        parse_browse_location(path)?;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = before_read;
        let request = file_window(&window)?.watch_request.clone();
        common::directory_watch::sync(&window, paths, request);
    }
    #[cfg(windows)]
    common::directory_watch::sync(&window, paths, before_read.unwrap_or(false)).await?;
    Ok(())
}

#[tauri::command]
async fn list_directory(
    window: WebviewWindow,
    path: String,
) -> Result<common::libfs::DirectoryListing, FsError> {
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, "list folder", &path, error))?;
    filesystem::read("list folder", path, |path| {
        match parse_browse_location(path)
            .map_err(|error| FsError::new(FsErrorCode::InvalidInput, "list folder", path, error))?
        {
            BrowseLocation::Local(path) => common::libfs::list_directory(path),
            #[cfg(target_os = "linux")]
            BrowseLocation::Provider(uri) => common::libfs::list_provider_directory(&gio::File::for_uri(uri.as_str())),
        }
    }).await
}

/// Returns bounded local directory suggestions for the location editor.
#[tauri::command]
async fn complete_location(window: WebviewWindow, path: String) -> Result<Vec<String>, FsError> {
    const OPERATION: &str = "complete location";
    validate_caller(&window)
        .map_err(|error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, &path, error))?;
    validate_filesystem_location(&path)
        .map_err(|error| FsError::new(FsErrorCode::InvalidInput, OPERATION, &path, error))?;
    static COMPLETION: Mutex<()> = Mutex::new(());
    filesystem::read(OPERATION, path, |path| {
        let Ok(_permit) = COMPLETION.try_lock() else {
            return Ok(Vec::new());
        };
        common::libfs::complete_directories(path).map_err(|error| FsError::io(OPERATION, path, error))
    })
    .await
}

fn parse_network_location(address: &str) -> Result<Url, String> {
    if address.len() > 65_536
        || address.bytes().any(|byte| byte.is_ascii_control())
        || address.contains("%00")
        || !address.contains("://")
    {
        return Err("Invalid network location".to_owned());
    }
    let uri = Url::parse(address).map_err(|_| "Invalid network location".to_owned())?;
    if !matches!(
        uri.scheme(),
        "smb" | "sftp" | "ftp" | "ftps" | "afp" | "nfs" | "dav" | "davs" | "mtp"
    ) || uri.host_str().is_none_or(str::is_empty)
        || uri.password().is_some()
        || uri.query().is_some()
        || uri.fragment().is_some()
    {
        return Err(
            "Enter a supported network URL without a password, query or fragment.".to_owned(),
        );
    }
    Ok(uri)
}

#[cfg(target_os = "linux")]
fn mount_browse_location(file: &gio::File, cancellable: &gio::Cancellable) -> Result<(), String> {
    use gio::prelude::*;
    use gtk::glib::{self, ControlFlow, MainContext, MainLoop, Priority};

    let context = MainContext::new();
    let result = std::rc::Rc::new(std::cell::Cell::new(None));
    context
        .with_thread_default(|| {
            let event_loop = MainLoop::new(Some(&context), false);
            let finish_loop = event_loop.clone();
            let finish_result = result.clone();
            let operation = gio::MountOperation::new();
            operation.connect_ask_password(|operation, _, _, _, flags| {
                if flags.contains(gio::AskPasswordFlags::ANONYMOUS_SUPPORTED) {
                    operation.set_anonymous(true);
                    operation.reply(gio::MountOperationResult::Handled);
                } else {
                    operation.reply(gio::MountOperationResult::Aborted);
                }
            });
            file.mount_enclosing_volume(
                gio::MountMountFlags::NONE,
                Some(&operation),
                Some(cancellable),
                move |mounted| {
                    finish_result.set(Some(mounted));
                    finish_loop.quit();
                },
            );
            let cancel_loop = event_loop.clone();
            let deadline = cancellable.clone();
            let timeout = glib::timeout_source_new(
                std::time::Duration::from_millis(100),
                None,
                Priority::DEFAULT,
                move || {
                    if deadline.is_cancelled() {
                        cancel_loop.quit();
                        ControlFlow::Break
                    } else {
                        ControlFlow::Continue
                    }
                },
            );
            timeout.attach(Some(&context));
            event_loop.run();
            timeout.destroy();
        })
        .map_err(|error| error.to_string())?;
    match result.take() {
        Some(Ok(())) => Ok(()),
        Some(Err(error)) if error.matches(gio::IOErrorEnum::AlreadyMounted) => Ok(()),
        Some(Err(error)) => Err(error.to_string()),
        None => Err("Timed out opening the network location.".into()),
    }
}

#[derive(serde::Serialize)]
struct NetworkBrowseEntry {
    name: String,
    address: String,
    server: bool,
}

#[tauri::command]
async fn browse_network(
    window: WebviewWindow,
    server: Option<String>,
) -> Result<Vec<NetworkBrowseEntry>, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        let location = match server {
            Some(address) => {
                let uri = parse_network_location(&address)?;
                if uri.scheme() != "smb"
                    || !matches!(uri.path(), "" | "/")
                    || !uri.username().is_empty()
                {
                    return Err(
                        "Enter an SMB server address without a share or credentials.".into(),
                    );
                }
                uri.into()
            }
            None => "network:///".to_owned(),
        };
        tauri::async_runtime::spawn_blocking(move || {
            use gio::prelude::*;

            common::libfs::with_provider_timeout(|cancellable| {
                let file = gio::File::for_uri(&location);
                let enumerate = || {
                    file.enumerate_children(
                        "standard::name,standard::display-name,standard::target-uri",
                        gio::FileQueryInfoFlags::NONE,
                        Some(cancellable),
                    )
                };
                let enumerator = match enumerate() {
                    Err(error) if error.matches(gio::IOErrorEnum::NotMounted) => {
                        mount_browse_location(&file, cancellable)?;
                        enumerate()
                    }
                    result => result,
                }
                .map_err(|error| error.to_string())?;
                let mut entries = Vec::new();
                let mut seen = std::collections::HashSet::new();
                while let Some(info) = enumerator
                    .next_file(Some(cancellable))
                    .map_err(|error| error.to_string())?
                {
                    let address = info
                        .attribute_string("standard::target-uri")
                        .unwrap_or_else(|| enumerator.child(&info).uri());
                    let Ok(mut uri) = parse_network_location(&address) else {
                        continue;
                    };
                    if matches!(uri.scheme(), "mtp" | "ftps") || !uri.username().is_empty() {
                        continue;
                    }
                    let server = uri.scheme() == "smb" && matches!(uri.path(), "" | "/");
                    if server {
                        uri.set_path("/");
                    }
                    let address = uri.to_string();
                    if seen.insert(address.clone()) {
                        entries.push(NetworkBrowseEntry {
                            name: info.display_name().to_string(),
                            address,
                            server,
                        });
                    }
                }
                entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
                Ok(entries)
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(windows)]
    {
        let server = server.as_deref().map(parse_network_location).transpose()?;
        tauri::async_runtime::spawn_blocking(move || common::windows_network::browse(server.as_ref()))
            .await
            .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = server;
        Err("Network browsing is available on Linux.".into())
    }
}

#[tauri::command]
async fn connect_network(
    window: WebviewWindow,
    address: String,
    reconnect: Option<bool>,
    password: Option<String>,
) -> Result<Option<String>, String> {
    validate_caller(&window)?;
    let uri = parse_network_location(&address)?;
    if uri.scheme() == "mtp" {
        return Err("Enter a supported server address.".into());
    }
    if password.as_ref().is_some_and(|value| value.len() > 4096 || value.contains('\0')) {
        return Err("Invalid server password.".into());
    }
    #[cfg(target_os = "linux")]
    {
        device_worker::connect(window, uri, reconnect.unwrap_or(false), password).await
    }
    #[cfg(windows)]
    {
        let owner = if reconnect.unwrap_or(false) {
            None
        } else {
            Some(window.hwnd().map_err(|error| error.to_string())?.0 as isize)
        };
        tauri::async_runtime::spawn_blocking(move || {
            common::windows_network::connect(&uri, owner, password.as_deref()).map(Some)
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Network connections are unavailable on this platform.".into())
}

#[tauri::command]
async fn resolve_mounted_location(
    window: WebviewWindow,
    address: String,
) -> Result<String, String> {
    validate_caller(&window)?;
    let uri = parse_network_location(&address)?;
    #[cfg(target_os = "linux")]
    {
        use gio::prelude::FileExt;
        static RESOLVER: std::sync::LazyLock<common::operation_queue::OperationQueue> =
            std::sync::LazyLock::new(Default::default);
        let permit = RESOLVER
            .try_start()
            .map_err(|_| "Another network location is being resolved.".to_owned())?;
        device_worker::resolve(move || {
            let _permit = permit;
            let file = gio::File::for_uri(uri.as_str());
            let path = file
                .path()
                .and_then(|path| path.into_os_string().into_string().ok());
            match path {
                Some(path) => {
                    validate_local_path(&path)?;
                    Ok(path)
                }
                None => Ok(uri.to_string()),
            }
        })
        .await?
    }
    #[cfg(windows)]
    {
        common::windows_network::resolve(&uri)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = uri;
        Err("Enter a mounted filesystem path.".to_owned())
    }
}

/// Opens a local regular file, launching native binaries directly on Linux.
#[tauri::command]
async fn open_entry(window: WebviewWindow, path: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_filesystem_location(&path)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let path = Path::new(&path);
            let uri = common::libfs::entry_uri(path)?;
            if common::libfs::is_native_program(path) {
                let mut child = std::process::Command::new(path)
                    .current_dir(path.parent().unwrap_or(Path::new("/")))
                    .stdin(std::process::Stdio::null())
                    .spawn()
                    .map_err(|error| format!("Could not run {}: {error}", path.display()))?;
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>)
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Open task failed: {error}"))?
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let metadata = std::fs::metadata(&path).map_err(|error| error.to_string())?;
            if !metadata.is_file() {
                return Err("Only regular files can be opened with an application".to_owned());
            }
            shell_open(&path).map_err(|code| format!("Default application launch failed ({code})"))
        })
        .await
        .map_err(|error| format!("Open task failed: {error}"))?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Opening files is not available on this platform yet".to_owned())
}

#[cfg(windows)]
fn shell_open(target: &str) -> Result<(), isize> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    let target: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(result)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct AssociatedApp {
    id: String,
    name: String,
}

#[cfg(target_os = "linux")]
fn app_content_type(path: &str) -> Result<String, String> {
    use gio::prelude::*;

    let info = gio::File::for_path(path)
        .query_info(
            "standard::type,standard::content-type",
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .map_err(|error| error.to_string())?;
    match info.file_type() {
        gio::FileType::Directory => Ok("inode/directory".into()),
        gio::FileType::Regular => info
            .content_type()
            .map(|value| value.to_string())
            .ok_or_else(|| "File type is unavailable".to_owned()),
        _ => Err("Only regular files and folders can be opened with an application".into()),
    }
}

#[tauri::command]
async fn open_with(
    window: WebviewWindow,
    path: String,
    app_id: Option<String>,
) -> Result<Option<Vec<AssociatedApp>>, String> {
    validate_caller(&window)?;
    validate_filesystem_location(&path)?;
    if let Some(id) = app_id.as_deref() {
        validate_application_id(id)?;
    }
    #[cfg(target_os = "linux")]
    {
        let settings = window
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?
            .join("settings.json");
        tauri::async_runtime::spawn_blocking(move || {
            use gio::prelude::*;

            let content_type = app_content_type(&path)?;
            let file = gio::File::for_path(&path);
            if content_type == "inode/directory" {
                if let Some(id) = app_id.as_deref() {
                    let saved = window
                        .state::<common::config::Config>()
                        .folder_app(&settings, &path)
                        .map_err(|e| e.to_string())?;
                    if saved.is_some_and(|app| app.id == id) {
                        launch_folder_app(id, file)?;
                        return Ok(Some(Vec::new()));
                    }
                }
            }
            let mut seen = std::collections::HashSet::new();
            let mut choices = Vec::new();
            for app in gio::AppInfo::all_for_type(&content_type) {
                let Some(id) = app.id() else { continue };
                if validate_application_id(&id).is_err()
                    || !app.should_show()
                    || !(app.supports_files() || app.supports_uris())
                    || !seen.insert(id.to_string())
                {
                    continue;
                }
                if app_id.as_deref() == Some(id.as_str()) {
                    app.launch(&[file], gio::AppLaunchContext::NONE)
                        .map_err(|error| error.to_string())?;
                    return Ok(Some(Vec::new()));
                }
                if app_id.is_none() && choices.len() < 100 {
                    choices.push(AssociatedApp {
                        id: id.to_string(),
                        name: app.display_name().to_string(),
                    });
                }
            }
            if app_id.is_some() {
                return Err("That application is no longer associated with this item type".into());
            }
            Ok(Some(choices))
        })
        .await
        .map_err(|error| format!("Open With task failed: {error}"))?
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            common::windows_shell::open_with(&path, app_id.as_deref())
        })
        .await
        .map_err(|error| format!("Open With task failed: {error}"))?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app_id;
        Ok(None)
    }
}

#[cfg(target_os = "linux")]
fn launch_folder_app(id: &str, file: gio::File) -> Result<(), String> {
    use gio::prelude::*;

    let app = gio::DesktopAppInfo::new(id)
        .filter(|app| app.supports_files() || app.supports_uris())
        .ok_or("Saved application unavailable. Choose another with Open With.")?;
    app.launch(&[file], gio::AppLaunchContext::NONE)
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn default_app_checkbox(content_type: &str) -> gtk::CheckButton {
    use gtk::prelude::*;

    let button = gtk::CheckButton::with_label(if content_type == "inode/directory" {
        "Remember for this folder in SFM"
    } else {
        "Set as default for this file type"
    });
    button.set_margin_start(12);
    button.set_tooltip_text(Some(content_type));
    button
}

#[cfg(target_os = "linux")]
fn launch_chosen_app(
    app: &gio::AppInfo,
    path: &str,
    content_type: &str,
    remember: bool,
) -> Result<Option<AssociatedApp>, String> {
    use gio::prelude::*;

    app.launch(&[gio::File::for_path(path)], gio::AppLaunchContext::NONE)
        .map_err(|error| error.to_string())?;
    if remember && content_type == "inode/directory" {
        let id = app
            .id()
            .ok_or("Opened folder, but the application has no saved identifier")?;
        validate_application_id(&id)?;
        return Ok(Some(AssociatedApp {
            id: id.to_string(),
            name: app.display_name().to_string(),
        }));
    }
    if remember {
        app.set_as_default_for_type(content_type).map_err(|error| {
            format!("Opened item, but could not set the default application: {error}")
        })?;
    }
    Ok(None)
}

#[tauri::command]
async fn open_with_other(
    window: WebviewWindow,
    path: String,
    forget: Option<bool>,
) -> Result<Option<AssociatedApp>, String> {
    validate_caller(&window)?;
    validate_filesystem_location(&path)?;
    #[cfg(target_os = "linux")]
    {
        let settings = window
            .path()
            .app_config_dir()
            .map_err(|e| e.to_string())?
            .join("settings.json");
        let config = window.state::<common::config::Config>();
        if forget == Some(true) {
            config
                .set_folder_app(&settings, &path, None)
                .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        let folder = path.clone();
        let target = path.clone();
        let content_type = tauri::async_runtime::spawn_blocking(move || app_content_type(&target))
            .await
            .map_err(|error| error.to_string())??;
        let (sender, mut receiver) = tauri::async_runtime::channel(1);
        let app_window = window.clone();
        window
            .run_on_main_thread(move || {
                use gtk::prelude::*;

                let parent = match app_window.gtk_window() {
                    Ok(parent) => parent,
                    Err(error) => {
                        let _ = sender.try_send(Err(error.to_string()));
                        return;
                    }
                };
                let dialog = gtk::Dialog::with_buttons(
                    Some("Open With Other Application"),
                    Some(&parent),
                    gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
                    &[
                        ("Cancel", gtk::ResponseType::Cancel),
                        ("Open", gtk::ResponseType::Ok),
                    ],
                );
                dialog.set_default_size(520, 420);
                dialog.set_default_response(gtk::ResponseType::Ok);
                let chooser = gtk::AppChooserWidget::new(&content_type);
                chooser.set_show_all(true);
                dialog.content_area().pack_start(&chooser, true, true, 0);
                chooser.show();
                let set_default = default_app_checkbox(&content_type);
                dialog
                    .content_area()
                    .pack_start(&set_default, false, false, 8);
                set_default.show();
                dialog.set_response_sensitive(
                    gtk::ResponseType::Ok,
                    chooser
                        .app_info()
                        .is_some_and(|app| app.supports_files() || app.supports_uris()),
                );
                let weak_dialog = dialog.downgrade();
                chooser.connect_application_selected(move |_, app| {
                    if let Some(dialog) = weak_dialog.upgrade() {
                        dialog.set_response_sensitive(
                            gtk::ResponseType::Ok,
                            app.supports_files() || app.supports_uris(),
                        );
                    }
                });
                let weak_dialog = dialog.downgrade();
                chooser.connect_application_activated(move |_, app| {
                    if let Some(dialog) = weak_dialog
                        .upgrade()
                        .filter(|_| app.supports_files() || app.supports_uris())
                    {
                        dialog.response(gtk::ResponseType::Ok);
                    }
                });

                gtk::glib::MainContext::default().spawn_local(async move {
                    let response = dialog.run_future().await;
                    let app = chooser
                        .app_info()
                        .filter(|app| app.supports_files() || app.supports_uris());
                    let remember = set_default.is_active();
                    dialog.close();
                    let result = if response == gtk::ResponseType::Ok {
                        app.ok_or_else(|| "Select an application".to_owned())
                            .and_then(|app| launch_chosen_app(&app, &path, &content_type, remember))
                    } else {
                        Ok(None)
                    };
                    let _ = sender.try_send(result);
                });
            })
            .map_err(|error| error.to_string())?;
        let choice = receiver
            .recv()
            .await
            .ok_or("The application chooser closed unexpectedly")??;
        if let Some(app) = &choice {
            config
                .set_folder_app(&settings, &folder, Some(app))
                .map_err(|e| format!("Opened folder, but could not save its application: {e}"))?;
        }
        Ok(choice)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::ERROR_CANCELLED;
        use windows_sys::Win32::UI::Shell::{
            SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO,
        };

        let target = tauri::async_runtime::spawn_blocking(move || {
            let metadata = std::fs::metadata(&path).map_err(|error| error.to_string())?;
            if !metadata.is_file() {
                return Err("Only regular files can be opened with an application".to_owned());
            }
            Ok(path.encode_utf16().chain([0]).collect::<Vec<_>>())
        })
        .await
        .map_err(|error| format!("Open With task failed: {error}"))??;
        let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
        let (sender, mut receiver) = tauri::async_runtime::channel(1);
        window
            .run_on_main_thread(move || {
                let options = OPENASINFO {
                    pcszFile: target.as_ptr(),
                    pcszClass: std::ptr::null(),
                    oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION,
                };
                let result = unsafe { SHOpenWithDialog(owner as _, &options) };
                let cancelled = (0x8007_0000 | ERROR_CANCELLED) as i32;
                let outcome = if result >= 0 || result == cancelled {
                    Ok(())
                } else {
                    Err(format!(
                        "The Windows app picker failed (0x{:08X})",
                        result as u32
                    ))
                };
                let _ = sender.try_send(outcome);
            })
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .await
            .ok_or("The Windows app picker closed unexpectedly")?
            .map(|_| None)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("The system application chooser is unavailable on this platform".into())
}

#[tauri::command]
async fn open_terminal(window: WebviewWindow, path: String) -> Result<(), String> {
    launch_folder_tool(window, path, false).await
}

#[tauri::command]
async fn disk_usage_analyzer(window: WebviewWindow, path: String) -> Result<(), String> {
    launch_folder_tool(window, path, true).await
}

async fn launch_folder_tool(
    window: WebviewWindow,
    path: String,
    analyze: bool,
) -> Result<(), String> {
    validate_caller(&window)?;
    validate_filesystem_location(&path)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::{
                process::{Command, Stdio},
                sync::mpsc,
                thread,
                time::Duration,
            };

            if !std::fs::metadata(&path)
                .map_err(|error| error.to_string())?
                .is_dir()
            {
                return Err("This action requires a folder".to_owned());
            }
            // Resolve executables before changing directory, and keep relative
            // PATH entries out of the desktop launcher's own search.
            let search: Vec<_> =
                std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                    .filter(|directory| directory.is_absolute())
                    .collect();
            let executable_path =
                std::env::join_paths(&search).map_err(|error| error.to_string())?;
            let mut failures = Vec::new();
            let terminals = [
                ("xdg-terminal-exec", Some("--dir=")),
                ("gnome-terminal", Some("--working-directory=")),
                ("x-terminal-emulator", None),
                ("xterm", None),
            ];
            let candidates = if analyze {
                &[("baobab", None)][..]
            } else {
                &terminals[..]
            };
            for &(program, directory_flag) in candidates {
                let Some(executable) = search
                    .iter()
                    .map(|directory| directory.join(program))
                    .find(|candidate| candidate.is_file())
                else {
                    continue;
                };
                let mut command = Command::new(executable);
                command
                    .current_dir(&path)
                    .env("PATH", &executable_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if analyze {
                    command.arg(&path);
                } else if let Some(flag) = directory_flag {
                    command.arg(format!("{flag}{path}"));
                }
                let mut child = match command.spawn() {
                    Ok(child) => child,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        failures.push(format!("{program}: {error}"));
                        continue;
                    }
                };
                // Reap the child without keeping the request open for the lifetime
                // of the terminal. An immediate launcher failure can use a fallback.
                let (sender, receiver) = mpsc::sync_channel(1);
                thread::spawn(move || {
                    let _ = sender.send(child.wait());
                });
                match receiver.recv_timeout(Duration::from_millis(300)) {
                    Ok(Ok(status)) if status.success() => return Ok(()),
                    Ok(Ok(status)) => failures.push(format!("{program}: {status}")),
                    Ok(Err(error)) => failures.push(format!("{program}: {error}")),
                    Err(mpsc::RecvTimeoutError::Timeout) => return Ok(()),
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("Application launcher stopped unexpectedly".to_owned());
                    }
                }
            }
            if failures.is_empty() {
                Err(if analyze {
                    "Disk Usage Analyzer (Baobab) is not installed"
                } else {
                    "No supported terminal is installed"
                }
                .to_owned())
            } else {
                Err(format!(
                    "Application launch failed ({})",
                    failures.join(", ")
                ))
            }
        })
        .await
        .map_err(|error| format!("Launcher task failed: {error}"))?
    }
    #[cfg(windows)]
    {
        if analyze {
            return Err("Disk Usage Analyzer is unavailable on Windows".into());
        }
        tauri::async_runtime::spawn_blocking(move || {
            use std::os::windows::{ffi::OsStringExt, process::CommandExt};
            use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

            let mut system = vec![0; 32_768];
            let length =
                unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
            if length == 0 || length >= system.len() {
                return Err("Windows system folder unavailable".into());
            }
            let system = PathBuf::from(std::ffi::OsString::from_wide(&system[..length]));
            let mut terminal =
                std::process::Command::new(system.join("WindowsPowerShell/v1.0/powershell.exe"));
            terminal
                .args(["-NoLogo", "-NoProfile"])
                .current_dir(&path)
                .creation_flags(0x10) // CREATE_NEW_CONSOLE
                .spawn()
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| format!("Launcher task failed: {error}"))?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = analyze;
        Err("This action is currently available on Linux".to_owned())
    }
}

#[tauri::command]
async fn start_search(
    window: WebviewWindow,
    path: String,
    query: String,
    show_hidden: bool,
    options: common::search::SearchOptions,
) -> Result<String, String> {
    validate_caller(&window)?;
    let searches = &file_window(&window)?.searches;
    match parse_browse_location(&path)? {
        BrowseLocation::Local(_) => {
            let searches = Arc::clone(searches);
            tauri::async_runtime::spawn_blocking(move || {
                searches.start(Path::new(&path), &query, show_hidden, options)
            })
            .await
            .map_err(|error| error.to_string())?
        }
        #[cfg(target_os = "linux")]
        BrowseLocation::Provider(uri) => searches.start_provider(uri.into(), &query, show_hidden, options),
    }
}

#[tauri::command]
async fn next_search(
    window: WebviewWindow,
    id: String,
) -> Result<common::search::SearchPage, FsError> {
    const OPERATION: &str = "read search results";
    let denied = |error| FsError::new(FsErrorCode::PermissionDenied, OPERATION, "", error);
    validate_caller(&window).map_err(denied)?;
    let searches = Arc::clone(&file_window(&window).map_err(denied)?.searches);
    let id = id.parse().map_err(|_| {
        FsError::new(FsErrorCode::InvalidInput, OPERATION, "", "Invalid search identifier")
    })?;
    filesystem::read(OPERATION, String::new(), move |_| {
        searches.next(id).map_err(|error| FsError::new(FsErrorCode::Io, OPERATION, "", error))
    }).await
}

#[tauri::command]
fn cancel_search(
    window: WebviewWindow,
    id: String,
) -> Result<(), String> {
    validate_caller(&window)?;
    let searches = &file_window(&window)?.searches;
    searches.cancel(id.parse().map_err(|_| "Invalid search identifier")?);
    Ok(())
}

/**
 * Retrieves the parent directory of the specified path.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `path` - The path for which to retrieve the parent directory.
 *
 * # Returns
 * * `Ok(Some(parent))` with the parent directory if available.
 * * `Ok(None)` if the path has no parent.
 * * `Err` with an error message if the caller is not trusted or the path is invalid.
 */

#[tauri::command]
fn parent_directory(window: WebviewWindow, path: String) -> Result<Option<String>, String> {
    validate_caller(&window)?;
    match parse_browse_location(&path)? {
        BrowseLocation::Local(path) => Ok(Path::new(path)
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())),
        #[cfg(target_os = "linux")]
        BrowseLocation::Provider(uri) => {
            use gio::prelude::FileExt;
            Ok(gio::File::for_uri(uri.as_str())
                .parent()
                .map(|parent| parent.uri().to_string())
                .filter(|parent| parse_network_location(parent).is_ok()))
        }
    }
}

/**
 * Retrieves the root of the filesystem for the specified path.
 *
 * # Arguments
 * * `window` - The webview window making the request.
 * * `path` - The path for which to retrieve the filesystem root.
 *
 * # Returns
 * * `Ok(root)` with the root of the filesystem if available.
 * * `Err` with an error message if the caller is not trusted or the path is invalid.
 */
#[tauri::command]
fn filesystem_root(window: WebviewWindow, path: String) -> Result<String, String> {
    validate_caller(&window)?;
    validate_local_path(&path)?;
    let mut root = PathBuf::new();
    for component in Path::new(&path).components() {
        root.push(component.as_os_str());
        if matches!(component, Component::RootDir) {
            break;
        }
    }
    Ok(root.to_string_lossy().into_owned())
}

/**
 * Minimizes the specified window.
 *
 * # Arguments
 * * `window` - The webview window to minimize.
 *
 * # Returns
 * * `Ok(())` if the window was successfully minimized.
 * * `Err` with an error message if the caller is not trusted or the operation failed.
 */
#[tauri::command]
async fn minimize_window(window: WebviewWindow) -> Result<(), String> {
    validate_caller(&window)?;
    window.minimize().map_err(|error| error.to_string())
}

/**
 * Toggles the maximized state of the specified window.
 *
 * # Arguments
 * * `window` - The webview window to toggle maximization for.
 *
 * # Returns
 * * `Ok(())` if the window was successfully toggled.
 * * `Err` with an error message if the caller is not trusted or the operation failed.
 */
#[tauri::command]
async fn toggle_maximize(window: WebviewWindow) -> Result<(), String> {
    validate_caller(&window)?;
    if window.is_maximized().map_err(|error| error.to_string())? {
        window.unmaximize().map_err(|error| error.to_string())
    } else {
        window.maximize().map_err(|error| error.to_string())
    }
}
#[tauri::command]
fn toggle_devtools(window: WebviewWindow) {
    if window.is_devtools_open() {
        window.close_devtools();
    } else {
        window.open_devtools();
    }
}
#[tauri::command]
fn toggle_fullscreen(window: WebviewWindow) -> Result<(), String> {
    validate_caller(&window)?;
    let fullscreen = window.is_fullscreen().map_err(|error| error.to_string())?;
    window
        .set_fullscreen(!fullscreen)
        .map_err(|error| error.to_string())
}

/**
 * Closes the specified window.
 *
 * # Arguments
 * * `window` - The webview window to close.
 *
 * # Returns
 * * `Ok(())` if the window was successfully closed.
 * * `Err` with an error message if the caller is not trusted or the operation failed.
 */
#[tauri::command]
async fn close_window(window: WebviewWindow) -> Result<(), String> {
    validate_caller(&window)?;
    window.close().map_err(|error| error.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    name: String,
    version: String,
    description: &'static str,
}

#[tauri::command]
fn app_info(window: WebviewWindow) -> Result<AppInfo, String> {
    validate_caller(&window)?;
    let package = window.app_handle().package_info();
    Ok(AppInfo {
        name: package.name.clone(),
        version: package.version.to_string(),
        description: env!("CARGO_PKG_DESCRIPTION"),
    })
}

#[cfg(target_os = "linux")]
struct ExternalDrag {
    uris: Vec<String>,
    finish: tauri::async_runtime::Sender<Result<(), String>>,
}

#[cfg(target_os = "linux")]
thread_local! {
    static EXTERNAL_DRAG: std::cell::RefCell<Option<ExternalDrag>> = const { std::cell::RefCell::new(None) };
}

#[tauri::command]
async fn drag_files_out(window: WebviewWindow, paths: Vec<String>) -> Result<(), String> {
    validate_caller(&window)?;
    if paths.is_empty() || paths.len() > 256 {
        return Err("Select between 1 and 256 local items to drag out.".into());
    }
    for path in &paths {
        validate_local_path(path)?;
    }
    #[cfg(target_os = "linux")]
    {
        use gio::prelude::*;
        use gtk::{gdk, prelude::*};
        let uris = paths
            .iter()
            .map(|path| gio::File::for_path(path).uri().to_string())
            .collect();
        let (finish, mut response) = tauri::async_runtime::channel(1);
        let source_window = window.clone();
        window
            .run_on_main_thread(move || {
                let start = || {
                    if EXTERNAL_DRAG.with(|drag| drag.borrow().is_some()) {
                        return Err("An external drag is already in progress.".to_owned());
                    }
                    let source = source_window.gtk_window().map_err(|e| e.to_string())?;
                    let surface = source.window().ok_or("The drag window is unavailable.")?;
                    let pointer = surface
                        .display()
                        .default_seat()
                        .and_then(|seat| seat.pointer())
                        .ok_or("The pointer is unavailable.")?;
                    let (_, x, y, buttons) = surface.device_position(&pointer);
                    if !buttons.contains(gdk::ModifierType::BUTTON1_MASK) {
                        return Err("The drag button was released.".into());
                    }
                    let mut event = gdk::Event::new(gdk::EventType::ButtonPress);
                    event.set_device(Some(&pointer));
                    // Another SFM window is a valid recipient of the URI list.
                    let targets = gtk::TargetList::new(&[gtk::TargetEntry::new(
                        "text/uri-list",
                        gtk::TargetFlags::empty(),
                        0,
                    )]);
                    let context = source
                        .drag_begin_with_coordinates(
                            &targets,
                            gdk::DragAction::COPY,
                            1,
                            Some(&event),
                            x,
                            y,
                        )
                        .ok_or("GTK could not start the file drag.")?;
                    context.drag_set_icon_default();
                    EXTERNAL_DRAG.with(|drag| {
                        *drag.borrow_mut() = Some(ExternalDrag {
                            uris,
                            finish: finish.clone(),
                        })
                    });
                    Ok(())
                };
                if let Err(error) = start() {
                    let _ = finish.try_send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        response
            .recv()
            .await
            .unwrap_or_else(|| Err("The file drag was interrupted.".into()))
    }
    #[cfg(windows)]
    {
        let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
        let (finish, mut response) = tauri::async_runtime::channel(1);
        window.run_on_main_thread(move || {
            let outcome = common::windows_shell::drag_files(owner, &paths);
            let _ = finish.try_send(outcome);
        }).map_err(|error| error.to_string())?;
        response.recv().await.unwrap_or_else(|| Err("The file drag was interrupted.".into()))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Dragging to other apps is currently available on Linux.".into())
}

const HOMEPAGE: &str = "https://github.com/stxlogic/sfm";

#[tauri::command]
async fn open_project_homepage(window: WebviewWindow) -> Result<(), String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        gio::AppInfo::launch_default_for_uri(HOMEPAGE, None::<&gio::AppLaunchContext>)
            .map_err(|error| error.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(HOMEPAGE)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(windows)]
    {
        shell_open(HOMEPAGE).map_err(|code| format!("Default browser launch failed ({code})"))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    Err("Opening the project homepage is unavailable on this platform".into())
}

#[tauri::command]
fn recent_supported(window: WebviewWindow) -> Result<bool, String> {
    validate_caller(&window)?;
    Ok(cfg!(any(target_os = "linux", windows)))
}

#[tauri::command]
async fn list_recent(window: WebviewWindow) -> Result<common::libfs::ProgressiveListing, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(|| {
            Ok(common::libfs::ProgressiveListing::read_recent(
                common::recent::paths()?,
                Vec::new(),
                Default::default(),
            ))
        })
        .await
        .map_err(|error| error.to_string())?
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(common::windows_shell::recent)
            .await
            .map_err(|error| error.to_string())?
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Recent is unavailable on this platform".into())
}

#[tauri::command]
async fn load_recent_entry(
    window: WebviewWindow,
    uri: String,
) -> Result<Option<common::libfs::FileEntry>, String> {
    validate_caller(&window)?;
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || common::recent::deferred_entry(&uri))
            .await
            .map_err(|error| error.to_string())?
    }
    #[cfg(windows)]
    {
        validate_filesystem_location(&uri)?;
        static RECENT_READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        filesystem::read_with_timeout(
            &RECENT_READS,
            "load remote Recent entry",
            uri,
            std::time::Duration::from_secs(5),
            |path| Ok(common::windows_shell::deferred_entry(path)),
        )
        .await
        .map_err(|error| error.to_string())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = uri;
        Err("Recent is unavailable on this platform".into())
    }
}

#[tauri::command]
async fn list_dashboard(
    window: WebviewWindow,
    workspace_paths: Vec<String>,
) -> Result<common::libfs::ProgressiveListing, String> {
    validate_caller(&window)?;
    for path in &workspace_paths {
        validate_local_path(path)?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        use common::libfs::{ListingFailure, ProgressiveListing};
        let mut listing = ProgressiveListing::default();
        #[cfg(target_os = "linux")]
        {
            let paths = common::recent::paths().unwrap_or_else(|message| {
                listing.failures.push(ListingFailure {
                    path: "Recent".into(),
                    message,
                });
                Vec::new()
            });
            ProgressiveListing::read_recent(paths, workspace_paths, listing)
        }
        #[cfg(not(target_os = "linux"))]
        {
            #[cfg(windows)]
            match common::windows_shell::recent() {
                Ok(recent) => listing = recent,
                Err(message) => listing.failures.push(ListingFailure { path: "Recent".into(), message }),
            }
            let mut seen = std::collections::HashSet::new();
            seen.extend(listing.entries.iter().map(|entry| entry.path.to_owned()));
            for path in workspace_paths {
                if !seen.insert(path.clone()) {
                    continue;
                }
                #[cfg(windows)]
                if common::windows_shell::defer_remote(&mut listing, &path) {
                    continue;
                }
                match common::libfs::get_file(Path::new(&path)) {
                    Ok(entry) => listing.entries.push(entry),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => listing.failures.push(ListingFailure {
                        path,
                        message: error.to_string(),
                    }),
                }
            }
            listing
        }
    })
    .await
    .map_err(|error| error.to_string())
}

fn electron_import() -> Option<(common::config::Values, Option<WindowSize>)> {
    let root = dirs::config_dir()?;
    ["electron-file-manager", "Electron File Manager"]
        .into_iter()
        .find_map(|name| {
            let (values, dimensions) = common::config::read_electron(&root.join(name));
            let size =
                dimensions.and_then(|(width, height)| WindowSize::from_dimensions(width, height));
            (!values.is_empty() || size.is_some()).then_some((values, size))
        })
}

#[derive(Deserialize)]
struct ElectronNetworkProfile {
    #[serde(rename = "type")]
    protocol: String,
    server: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    remote_path: String,
    #[serde(default)]
    auto_reconnect: bool,
}

impl ElectronNetworkProfile {
    fn address(self) -> Option<String> {
        let protocol = match self.protocol.as_str() {
            "ssh" | "sshfs" | "sftp" => "sftp",
            "smb" | "ftp" | "ftps" | "afp" | "nfs" | "dav" | "davs" => &self.protocol,
            _ => return None,
        };
        let server = self.server.trim();
        let address = match server.split_once("://") {
            Some(("ssh" | "sshfs" | "sftp", target)) if protocol == "sftp" => target,
            Some((scheme, target)) if scheme == protocol => target,
            Some(_) => return None,
            None => server,
        };
        let mut uri = parse_network_location(&format!("{protocol}://{address}")).ok()?;
        if !uri.username().is_empty() {
            return None;
        }
        if self.port != 0 && uri.port().is_none() {
            uri.set_port(Some(self.port)).ok()?;
        }
        if uri.path().is_empty() && !self.remote_path.is_empty() {
            uri.path_segments_mut()
                .ok()?
                .extend(self.remote_path.trim_start_matches('/').split('/'));
        }
        if (protocol == "smb" && uri.path().trim_matches('/').is_empty())
            || (protocol == "nfs" && uri.path().is_empty())
        {
            return None;
        }
        if protocol != "nfs" {
            uri.set_username(&self.username.trim().replace('%', "%25")).ok()?;
        }
        Some(uri.into())
    }
}

fn read_electron_network() -> common::config::NetworkProfiles {
    let Some(root) = dirs::config_dir() else {
        return Default::default();
    };
    let mut addresses = common::config::NetworkProfiles::new();
    for name in [
        "electron-file-manager",
        "Electron File Manager",
        "string-file-manager",
        "sfm",
    ] {
        let Some(serde_json::Value::Array(profiles)) = common::config::read_electron_json(
            &root.join(name).join("network.json"),
            1024 * 1024,
        ) else {
            continue;
        };
        for profile in profiles.into_iter().filter_map(|profile| {
            serde_json::from_value::<ElectronNetworkProfile>(profile).ok()
        }) {
            let reconnect = profile.auto_reconnect;
            if let Some(address) = profile.address() {
                addresses.entry(address).or_insert(reconnect);
            }
        }
    }
    addresses
}

#[tauri::command]
fn load_config(
    window: WebviewWindow,
    config: State<'_, common::config::Config>,
    legacy: common::config::Values,
) -> Result<common::config::Values, String> {
    validate_caller(&window)?;
    let directory = window
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?;
    let mut legacy = legacy;
    legacy.remove("sfm.folderApps");
    let mut imported_size = None;
    let settings = config
        .load(&directory.join("settings.json"), legacy, |current| {
            let (values, size) = electron_import().unwrap_or_default();
            for (key, value) in values {
                current.entry(key).or_insert(value);
            }
            let profiles = read_electron_network();
            if !profiles.is_empty() {
                let mut merged = current
                    .get("sfm.network.profiles")
                    .and_then(|value| common::config::network_profiles(value).ok())
                    .unwrap_or_default();
                for (address, reconnect) in profiles {
                    merged.entry(address).or_insert(reconnect);
                }
                current.insert("sfm.network.profiles".into(), serde_json::to_string(&merged)?);
            }
            let size_path = directory.join("window-size.json");
            if let Some(size) = size.filter(|_| WindowSize::read(&size_path).is_none()) {
                size.save(&size_path)?;
                imported_size = Some(size);
            }
            Ok(())
        })
        .map_err(|error| error.to_string())?;
    if let Some(size) = imported_size {
        if let Err(error) = window.set_size(tauri::LogicalSize::new(size.width, size.height)) {
            eprintln!("Could not apply imported window size: {error}");
        }
    }
    Ok(settings)
}

#[tauri::command]
fn save_config(
    window: WebviewWindow,
    config: State<'_, common::config::Config>,
    key: String,
    value: String,
) -> Result<(), String> {
    validate_caller(&window)?;
    let path = window
        .path()
        .app_config_dir()
        .map_err(|error| error.to_string())?
        .join("settings.json");
    config
        .save(&path, key, value)
        .map_err(|error| error.to_string())
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct WindowSize {
    width: u32,
    height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<(i32, i32)>,
}

impl WindowSize {
    fn valid(self) -> bool {
        (1..=16_384).contains(&self.width) && (1..=16_384).contains(&self.height)
    }

    fn from_dimensions(width: u32, height: u32) -> Option<Self> {
        let size = Self {
            width,
            height,
            position: None,
        };
        size.valid().then_some(size)
    }

    #[cfg(not(target_os = "linux"))]
    fn from_resize(window: &tauri::Window, physical: tauri::PhysicalSize<u32>) -> Option<Self> {
        if window.is_maximized().ok()?
            || window.is_minimized().ok()?
            || window.is_fullscreen().ok()?
        {
            return None;
        }
        let scale = window.scale_factor().ok()?;
        let size = physical.to_logical::<u32>(scale);
        let mut geometry = Self::from_dimensions(size.width, size.height)?;
        geometry.position = window.outer_position().ok().map(|position| {
            let position = position.to_logical::<i32>(scale);
            (position.x, position.y)
        });
        Some(geometry)
    }

    #[cfg(target_os = "linux")]
    fn current_gtk(window: &gtk::ApplicationWindow) -> Option<Self> {
        use gtk::{gdk::WindowState, prelude::*};

        let native = window.window()?;
        if native.state().intersects(
            WindowState::MAXIMIZED
                | WindowState::ICONIFIED
                | WindowState::FULLSCREEN
                | WindowState::TILED,
        ) {
            return None;
        }
        let (width, height) = if window.is_decorated() {
            // GtkWindow::size excludes the client-side resize margins.
            window.size()
        } else {
            (native.width(), native.height())
        };
        let mut geometry = Self::from_dimensions(width.try_into().ok()?, height.try_into().ok()?)?;
        if native.display().type_().name() == "GdkX11Display" {
            geometry.position = Some(window.position());
        }
        Some(geometry)
    }

    fn read(path: &Path) -> Option<Self> {
        let size = serde_json::from_slice::<Self>(&std::fs::read(path).ok()?).ok()?;
        size.valid().then_some(size)
    }

    fn save(self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let geometry = Self {
            position: self.position.or_else(|| Self::read(path)?.position),
            ..self
        };
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = std::fs::write(&temporary, serde_json::to_vec(&geometry)?)
            .and_then(|()| std::fs::rename(&temporary, path));
        if result.is_err() {
            let _ = std::fs::remove_file(temporary);
        }
        result
    }
}

fn build_file_window(
    app: &AppHandle,
    label: &str,
    source: Option<(&WebviewWindow, &str)>,
    state: &Arc<FileWindow>,
) -> Result<WebviewWindow, Box<dyn std::error::Error>> {
    #[cfg(not(target_os = "linux"))]
    let _ = state;
    let dev_url = app.config().build.dev_url.clone();
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .cloned()
        .ok_or_else(|| std::io::Error::other("Missing main window configuration"))?;
    config.label = label.to_owned();
    let saved = app
        .path()
        .app_config_dir()
        .ok()
        .and_then(|dir| WindowSize::read(&dir.join("window-size.json")));
    if let Some(saved) = saved {
        config.width = f64::from(saved.width);
        config.height = f64::from(saved.height);
    }
    let saved_position = saved
        .and_then(|geometry| geometry.position)
        .filter(|_| source.is_none());
    let saved_monitor = saved_position.and_then(|(x, y)| {
        app.available_monitors().ok()?.into_iter().find(|monitor| {
            let area = monitor.work_area();
            let start = area.position.to_logical::<f64>(monitor.scale_factor());
            let size = area.size.to_logical::<f64>(monitor.scale_factor());
            (start.x..start.x + size.width).contains(&f64::from(x))
                && (start.y..start.y + size.height).contains(&f64::from(y))
        })
    });
    let monitor = saved_monitor
        .or_else(|| source.and_then(|(window, _)| window.current_monitor().ok().flatten()))
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(monitor) = monitor {
        let work_area = monitor.work_area();
        let scale = monitor.scale_factor();
        let available = work_area.size.to_logical::<f64>(scale);
        config.width = config.width.min(available.width);
        config.height = config.height.min(available.height);
        let position = source
            .and_then(|(window, _)| window.outer_position().ok())
            .map(|position| {
                let position = position.to_logical::<f64>(scale);
                (position.x + 30.0, position.y + 30.0)
            })
            .or_else(|| saved_position.map(|(x, y)| (f64::from(x), f64::from(y))));
        if let Some((x, y)) = position {
            let start = work_area.position.to_logical::<f64>(scale);
            config.x = Some(x.clamp(start.x, start.x + (available.width - config.width).max(0.0)));
            config.y = Some(y.clamp(
                start.y,
                start.y + (available.height - config.height).max(0.0),
            ));
        }
    }
    config.width = config.width.max(config.min_width.unwrap_or(1.0));
    config.height = config.height.max(config.min_height.unwrap_or(1.0));
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?;
    #[cfg(windows)]
    if let Ok(additional_args) =
        std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
    {
        let additional_args = additional_args.trim();
        if !additional_args.is_empty() {
            builder = builder.additional_browser_args(&format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection {additional_args}"
            ));
        }
    }
    #[cfg(target_os = "linux")]
    {
        builder = builder.visible(false);
    }
    if let Some((_, path)) = source {
        let startup = serde_json::to_string(&serde_json::json!({ "label": label, "path": path }))?;
        builder = builder.initialization_script(format!("window.sfmWindowStartup = {startup};"));
    }
    let window = builder
        .on_navigation(move |url| is_trusted_navigation(url, dev_url.as_ref()))
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()?;
    #[cfg(windows)]
    {
        let target = window.clone();
        window.run_on_main_thread(move || {
            if let Err(error) = common::devices::watch_windows_devices(&target) {
                eprintln!("{error}");
            }
        })?;
    }
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;

        // GTK theme decorations sit outside the webview's rounded clip.
        let native_window = window.gtk_window()?;
        native_window.connect_drag_data_get(|_, _, data, _, _| {
            EXTERNAL_DRAG.with(|drag| {
                if let Some(drag) = drag.borrow().as_ref() {
                    let uris: Vec<_> = drag.uris.iter().map(String::as_str).collect();
                    data.set_uris(&uris);
                }
            });
        });
        native_window.connect_drag_end(|_, _| {
            EXTERNAL_DRAG.with(|drag| {
                if let Some(drag) = drag.borrow_mut().take() {
                    let _ = drag.finish.try_send(Ok(()));
                }
            });
        });
        let state = Arc::downgrade(state);
        // Tauri can report the previous GTK allocation. Wait for the
        // native window state to settle before saving a normal size.
        let resize_pending = std::rc::Rc::new(std::cell::Cell::new(false));
        native_window.connect_configure_event(move |window, _| {
            if !resize_pending.replace(true) {
                let window = window.downgrade();
                let pending = resize_pending.clone();
                let state = state.clone();
                gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(100),
                    move || {
                        pending.set(false);
                        if let (Some(state), Some(size)) = (
                            state.upgrade(),
                            window.upgrade().as_ref().and_then(WindowSize::current_gtk),
                        ) {
                            *state.normal_size.lock().unwrap() = Some(size);
                        }
                    },
                );
            }
            false
        });
        let app_handle = app.clone();
        let label = label.to_owned();
        native_window.connect_window_state_event(move |_, event| {
            use gtk::gdk::WindowState;
            let square_states =
                WindowState::MAXIMIZED | WindowState::FULLSCREEN | WindowState::TILED;
            if event.changed_mask().intersects(square_states) {
                if let Some(webview) = app_handle.get_webview_window(&label) {
                    let square = event.new_window_state().intersects(square_states);
                    let _ = webview.eval(&format!(
                        "document.documentElement.classList.toggle('window-maximized', {square})"
                    ));
                }
            }
            gtk::glib::Propagation::Proceed
        });
        native_window.style_context().add_class("sfm-window");
        if config.label == "main" {
            let css = gtk::CssProvider::new();
            css.load_from_data(
                b"window.sfm-window, window.sfm-window decoration { border: none; box-shadow: none; background: transparent; }",
            )?;
            if let Some(screen) = gtk::prelude::WidgetExt::screen(&native_window) {
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &css,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
        }
        window.show()?;
    }
    Ok(window)
}

fn create_file_window(
    app: &AppHandle,
    label: &str,
    source: Option<(&WebviewWindow, &str)>,
) -> Result<(), String> {
    let state = Arc::new(FileWindow::default());
    let registry = app.state::<FileWindows>();
    registry
        .windows
        .lock()
        .unwrap()
        .insert(label.to_owned(), state.clone());
    if let Err(error) = build_file_window(app, label, source, &state) {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
        registry.windows.lock().unwrap().remove(label);
        return Err(error.to_string());
    }
    Ok(())
}

fn validate_window_location(path: &str) -> Result<(), String> {
    if matches!(path, "Recent" | "Dashboard" | "Network" | "Settings") {
        return Ok(());
    }
    parse_browse_location(path).map(|_| ())
}

#[tauri::command]
async fn open_new_window(window: WebviewWindow, path: String) -> Result<(), String> {
    validate_caller(&window)?;
    validate_window_location(&path)?;
    let app = window.app_handle().clone();
    let id = app
        .state::<FileWindows>()
        .next_id
        .fetch_add(1, Ordering::Relaxed);
    let label = format!("file-window-{id}");

    #[cfg(not(target_os = "linux"))]
    return create_file_window(&app, &label, Some((&window, &path)));

    #[cfg(target_os = "linux")]
    {
        let (sender, mut result) = tauri::async_runtime::channel(1);
        let source = window.clone();
        window
            .run_on_main_thread(move || {
                let _ = sender.try_send(create_file_window(&app, &label, Some((&source, &path))));
            })
            .map_err(|error| error.to_string())?;
        result
            .recv()
            .await
            .ok_or_else(|| "Window creation was interrupted".to_owned())?
    }
}

fn file_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    let registry = window.state::<FileWindows>();
    let Some(state) = registry.get(window.label()) else {
        return;
    };
    match event {
        #[cfg(not(target_os = "linux"))]
        tauri::WindowEvent::Moved(_) if window.label() == "main" => {
            if let Some(size) = window
                .inner_size()
                .ok()
                .and_then(|physical| WindowSize::from_resize(window, physical))
            {
                *state.normal_size.lock().unwrap() = Some(size);
            }
        }
        #[cfg(not(target_os = "linux"))]
        tauri::WindowEvent::Resized(physical) => {
            if let Some(size) = WindowSize::from_resize(window, *physical) {
                *state.normal_size.lock().unwrap() = Some(size);
            }
            if let Some(webview) = window.get_webview_window(window.label()) {
                let square = window.is_maximized().unwrap_or(false)
                    || window.is_fullscreen().unwrap_or(false);
                let _ = webview.eval(format!(
                    "document.documentElement.classList.toggle('window-maximized', {square})"
                ));
            }
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            state.deletes.close_requested.store(true, Ordering::Release);
            state.copies.close_requested.store(true, Ordering::Release);
            let deleting = state.deletes.cancel_before_close();
            let copying = state.copies.cancel_before_close();
            if deleting || copying {
                api.prevent_close();
                return;
            }
            if window.label() == "main" {
                #[cfg(target_os = "linux")]
                let size = window
                    .gtk_window()
                    .ok()
                    .as_ref()
                    .and_then(WindowSize::current_gtk);
                #[cfg(not(target_os = "linux"))]
                let size = window
                    .inner_size()
                    .ok()
                    .and_then(|physical| WindowSize::from_resize(window, physical));
                let size = size.or(*state.normal_size.lock().unwrap());
                if let (Some(size), Ok(config_dir)) = (size, window.path().app_config_dir()) {
                    if let Err(error) = size.save(&config_dir.join("window-size.json")) {
                        eprintln!("Could not save window geometry: {error}");
                    }
                }
            }
        }
        tauri::WindowEvent::Destroyed => {
            state.previews.clear();
            registry.windows.lock().unwrap().remove(window.label());
            if let Some((_, flag)) = &state.folder_size.lock().unwrap().active {
                flag.store(true, Ordering::Release);
            }
            #[cfg(target_os = "linux")]
            common::directory_watch::clear(window.label(), state.watch_request.clone());
            #[cfg(windows)]
            let _ = common::directory_watch::clear(window.label());
        }
        _ => {}
    }
}

/**
 * The main entry point for the Tauri application.
 */
fn main() {
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(common::preview_worker::ARG))
    {
        let _ = common::preview_worker::serve();
        return;
    }
    #[cfg(target_os = "linux")]
    {
        // Avoid native Wayland rendering bugs, including on direct launches.
        std::env::set_var("GDK_BACKEND", "x11");
        // WebKitGTK 4.1 can otherwise start the content process unsandboxed.
        std::env::set_var("WEBKIT_FORCE_SANDBOX", "1");
        if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
            && tauri::webview_version().is_ok_and(|version| {
                version
                    .strip_prefix("2.")
                    .and_then(|rest| rest.split('.').next())
                    .and_then(|minor| minor.parse::<u32>().ok())
                    .is_some_and(|minor| minor < 54)
            })
        {
            // The older X11 DMA-BUF renderer can lose rows during a live resize.
            // WebKitGTK 2.54 reworked the fallback renderer, so keep its default.
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    tauri::Builder::default()
        .manage(common::config::Config::default())
        .manage(common::operation_queue::OperationQueue::default())
        .manage(FileWindows::default())
        .on_window_event(file_window_event)
        .setup(|app| {
            #[cfg(target_os = "linux")]
            delete_worker::recovery::configure(&app.path().app_config_dir()?);
            #[cfg(target_os = "linux")]
            common::system_theme::watch(app.handle());
            create_file_window(app.handle(), "main", None).map_err(std::io::Error::other)?;
            #[cfg(target_os = "linux")]
            {
                common::devices::watch_changes(app.handle());
                common::icon_manager::watch_theme(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            system_color_scheme,
            open_project_homepage,
            drag_files_out,
            load_config,
            save_config,
            image_preview,
            cancel_image_preview,
            home_directory,
            user_places,
            list_devices,
            device_disk_space,
            mount_device,
            unmount_device,
            eject_device,
            format_device,
            #[cfg(any(target_os = "linux", windows))]
            trash_action,
            recover_interrupted_deletes,
            list_directory,
            list_recent,
            load_recent_entry,
            list_dashboard,
            recent_supported,
            watch_directories,
            complete_location,
            resolve_mounted_location,
            connect_network,
            browse_network,
            #[cfg(windows)]
            edit_windows_permissions,
            entry_properties,
            folder_contents,
            set_entry_executable,
            folder_size,
            cancel_folder_size,
            system_file_icon,
            create_folder,
            list_document_templates,
            create_document,
            rename_entry,
            delete_supported,
            start_delete,
            cancel_delete,
            start_copy,
            cancel_copy,
            copy_supported,
            zip_compression_supported,
            parent_directory,
            open_entry,
            open_with,
            open_with_other,
            open_terminal,
            disk_usage_analyzer,
            start_search,
            next_search,
            cancel_search,
            filesystem_root,
            minimize_window,
            toggle_maximize,
            toggle_fullscreen,
            toggle_devtools,
            close_window,
            open_new_window
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tauri application");
}

#[cfg(test)]
mod security_tests {
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a GTK display (run under xvfb-run)"]
    fn open_with_default_is_opt_in() {
        use super::*;
        use gtk::prelude::*;

        // GIO caches XDG paths, so isolate them before GTK starts.
        if std::env::var_os("SFM_TEST_CHOOSER").is_none() {
            let root = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "security_tests::open_with_default_is_opt_in",
                ])
                .env("SFM_TEST_CHOOSER", "1")
                .env("XDG_CONFIG_HOME", root.path())
                .env("XDG_DATA_HOME", root.path())
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }

        gtk::init().unwrap();
        let mime = "application/x-sfm-test";
        let button = default_app_checkbox(mime);
        assert!(!button.is_active());
        let root = gio::glib::user_data_dir();
        let apps = root.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let id = "sfm-test.desktop";
        std::fs::write(
            apps.join(id),
            "[Desktop Entry]\nName=SFM Test\nType=Application\nExec=/bin/true %f\n",
        )
        .unwrap();
        let app = gio::DesktopAppInfo::new(id).unwrap().upcast();
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_str().unwrap();
        launch_chosen_app(&app, path, mime, button.is_active()).unwrap();
        assert!(gio::AppInfo::default_for_type(mime, false).is_none());
        button.clicked();
        let executable = root.join("missing-app");
        std::os::unix::fs::symlink("/bin/true", &executable).unwrap();
        let broken = gio::AppInfo::create_from_commandline(
            &executable,
            Some("Missing app"),
            gio::AppInfoCreateFlags::NONE,
        )
        .unwrap();
        std::fs::remove_file(executable).unwrap();
        assert!(launch_chosen_app(&broken, path, mime, button.is_active()).is_err());
        assert!(gio::AppInfo::default_for_type(mime, false).is_none());

        launch_chosen_app(&app, path, mime, button.is_active()).unwrap();
        let default = gio::AppInfo::default_for_type(mime, false).unwrap();
        assert_eq!(default.id().as_deref(), Some(id));

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_str().unwrap();
        let mime = app_content_type(path).unwrap();
        let button = default_app_checkbox(&mime);
        assert_eq!(
            button.label().as_deref(),
            Some("Remember for this folder in SFM")
        );
        assert!(!button.is_active());
        let folder_default =
            || gio::AppInfo::default_for_type(&mime, false).and_then(|app| app.id());
        let original = folder_default();
        assert!(launch_chosen_app(&app, path, &mime, button.is_active())
            .unwrap()
            .is_none());
        button.clicked();
        let saved = launch_chosen_app(&app, path, &mime, button.is_active())
            .unwrap()
            .unwrap();
        assert_eq!(saved.id, id);
        launch_folder_app(&saved.id, gio::File::for_path(path)).unwrap();
        assert!(launch_folder_app("sfm-missing.desktop", gio::File::for_path(path)).is_err());
        assert_eq!(folder_default(), original);

        let settings = root.join("settings.json");
        let config = common::config::Config::default();
        config
            .load(&settings, Default::default(), |_| Ok(()))
            .unwrap();
        config
            .set_folder_app(&settings, path, Some(&saved))
            .unwrap();
        assert_eq!(config.folder_app(&settings, path).unwrap().unwrap().id, id);
        assert!(config.folder_app(&settings, "/other").unwrap().is_none());
        config
            .set_folder_app(&settings, "/other", Some(&saved))
            .unwrap();
        config.set_folder_app(&settings, path, None).unwrap();
        assert!(config.folder_app(&settings, path).unwrap().is_none());
        assert_eq!(
            config.folder_app(&settings, "/other").unwrap().unwrap().id,
            id
        );
    }

    #[test]
    fn closing_one_window_cancels_only_its_own_jobs() {
        use super::*;
        let closing = FileWindow::default();
        let remaining = FileWindow::default();
        for window in [&closing, &remaining] {
            window
                .copies
                .active
                .lock()
                .unwrap()
                .insert(1, Arc::new(AtomicBool::new(false)));
            window
                .deletes
                .active
                .lock()
                .unwrap()
                .insert(1, Arc::new(AtomicBool::new(false)));
        }
        assert!(closing.copies.cancel_before_close());
        assert!(closing.deletes.cancel_before_close());
        assert!(closing.copies.active.lock().unwrap()[&1].load(Ordering::Acquire));
        assert!(closing.deletes.active.lock().unwrap()[&1].load(Ordering::Acquire));
        assert!(!remaining.copies.active.lock().unwrap()[&1].load(Ordering::Acquire));
        assert!(!remaining.deletes.active.lock().unwrap()[&1].load(Ordering::Acquire));
    }

    #[test]
    fn new_windows_only_accept_file_manager_locations() {
        use super::validate_window_location;
        #[cfg(windows)]
        let local = r"C:\Documents\A # folder";
        #[cfg(not(windows))]
        let local = "/home/test/A # folder";
        assert!(validate_window_location(local).is_ok());
        assert!(validate_window_location("Dashboard").is_ok());
        #[cfg(target_os = "linux")]
        assert!(validate_window_location("smb://server/share").is_ok());
        for location in [
            "relative/path",
            "https://example.com/",
            "smb://user:password@server/share",
            "a\0b",
        ] {
            assert!(validate_window_location(location).is_err(), "{location:?}");
        }
    }

    #[test]
    fn electron_network_import_converts_legacy_ssh_without_credentials() {
        let profile = serde_json::from_value::<super::ElectronNetworkProfile>(serde_json::json!({
            "type": "ssh",
            "server": "server",
            "port": 2222,
            "remote_path": "/My Files",
            "username": "user@example.org",
            "password": "plaintext",
            "encrypted_password": "keyring-data",
            "auto_reconnect": true
        }))
        .unwrap();
        assert_eq!(
            profile.address().as_deref(),
            Some("sftp://user%40example.org@server:2222/My%20Files")
        );
    }

    use super::{
        is_trusted_navigation, is_trusted_navigation_for_mode, validate_entry_name,
        validate_local_path, Url,
    };

    #[test]
    fn window_geometry_reads_existing_size_only_profiles() {
        let mut geometry: super::WindowSize =
            serde_json::from_str(r#"{"width":1200,"height":800}"#).unwrap();
        assert!(geometry.valid());
        assert_eq!(geometry.position, None);
        geometry.position = Some((-120, 80));
        let saved = serde_json::to_vec(&geometry).unwrap();
        let restored: super::WindowSize = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.position, Some((-120, 80)));

        let path =
            std::env::temp_dir().join(format!("sfm-window-geometry-{}.json", std::process::id()));
        restored.save(&path).unwrap();
        super::WindowSize::from_dimensions(900, 650).unwrap().save(&path).unwrap();
        let resized = super::WindowSize::read(&path).unwrap();
        assert_eq!((resized.width, resized.height), (900, 650));
        assert_eq!(resized.position, Some((-120, 80)));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn close_requests_cancel_and_wait_for_the_active_delete() {
        use super::{Arc, AtomicBool, DeleteJobs, Ordering};
        let jobs = DeleteJobs::default();
        assert!(!jobs.cancel_before_close());
        let flag = Arc::new(AtomicBool::new(false));
        jobs.active.lock().unwrap().insert(7, Arc::clone(&flag));
        assert!(jobs.cancel_before_close());
        assert!(flag.load(Ordering::Acquire));
        assert!(jobs.close_requested.load(Ordering::Acquire));
        assert!(!jobs.active.lock().unwrap().is_empty());
        jobs.active.lock().unwrap().clear();
        assert!(!jobs.cancel_before_close());
    }

    #[test]
    fn close_requests_cancel_and_wait_for_the_active_copy() {
        use super::{Arc, AtomicBool, CopyJobs, Ordering};
        let jobs = CopyJobs::default();
        assert!(!jobs.cancel_before_close());
        let flag = Arc::new(AtomicBool::new(false));
        let other_flag = Arc::new(AtomicBool::new(false));
        jobs.active.lock().unwrap().insert(9, Arc::clone(&flag));
        jobs.active
            .lock()
            .unwrap()
            .insert(10, Arc::clone(&other_flag));
        assert!(jobs.cancel_before_close());
        assert!(flag.load(Ordering::Acquire));
        assert!(other_flag.load(Ordering::Acquire));
        assert!(jobs.close_requested.load(Ordering::Acquire));
    }

    #[test]
    fn project_homepage_matches_about_and_stays_outside_the_webview() {
        let page = include_str!("../../frontend/renderer/index.html");
        assert!(page.contains(&format!(r#"id="project-homepage" href="{}""#, super::HOMEPAGE)));
        let url = Url::parse(super::HOMEPAGE).unwrap();
        assert_eq!(url.as_str(), "https://github.com/stxlogic/sfm");
        assert!(!is_trusted_navigation(&url, None));
    }

    #[test]
    fn navigation_allows_only_the_packaged_page() {
        let origin = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        assert!(is_trusted_navigation(
            &Url::parse(&format!("{origin}/renderer/index.html")).unwrap(),
            None
        ));
        for value in [
            "https://example.com/renderer/index.html",
            "file:///renderer/index.html",
            "about:blank",
            "tauri://evil/renderer/index.html",
            "http://tauri.localhost.evil/renderer/index.html",
            "tauri://localhost/renderer/dialogs/connect.html",
            "tauri://localhost/renderer/index.html?redirect=external",
        ] {
            assert!(
                !is_trusted_navigation(&Url::parse(value).unwrap(), None),
                "{value}"
            );
        }
    }

    #[test]
    fn development_origin_must_match_configured_loopback_server() {
        let configured = Url::parse("http://127.0.0.1:1430/").unwrap();
        let page = Url::parse("http://127.0.0.1:1430/renderer/index.html").unwrap();
        assert!(is_trusted_navigation_for_mode(
            &page,
            Some(&configured),
            true
        ));
        assert!(!is_trusted_navigation_for_mode(
            &page,
            Some(&configured),
            false
        ));
        assert_eq!(is_trusted_navigation(&page, Some(&configured)), cfg!(dev));
        for value in [
            "http://127.0.0.1:1431/renderer/index.html",
            "http://localhost:1430/renderer/index.html",
            "http://127.0.0.1:1430/other.html",
            "http://127.0.0.1:1430/renderer/index.html?redirect=external",
            "https://example.com/renderer/index.html",
        ] {
            assert!(
                !is_trusted_navigation(&Url::parse(value).unwrap(), Some(&configured)),
                "{value}"
            );
        }
        let remote = Url::parse("http://example.com:1430/").unwrap();
        let remote_page = Url::parse("http://example.com:1430/renderer/index.html").unwrap();
        assert!(!is_trusted_navigation(&remote_page, Some(&remote)));
    }

    #[test]
    fn local_paths_must_be_absolute_and_well_formed() {
        assert!(validate_local_path(std::env::temp_dir().to_str().unwrap()).is_ok());
        for value in [
            "",
            "relative/path",
            "sftp://host/path",
            "file:///tmp/test",
            "\0",
        ] {
            assert!(validate_local_path(value).is_err(), "{value:?}");
        }
        assert!(validate_local_path(&"x".repeat(65_537)).is_err());
    }

    #[test]
    fn browse_locations_keep_local_paths_and_provider_uris_distinct() {
        use super::{parse_browse_location, BrowseLocation};
        let temp = std::env::temp_dir();
        let path = temp.to_str().unwrap();
        assert!(matches!(parse_browse_location(path), Ok(BrowseLocation::Local(value)) if value == path));
        for path in ["relative/folder", "file:///tmp/folder", "https://example.com/folder"] {
            assert!(parse_browse_location(path).is_err(), "{path}");
        }
        #[cfg(target_os = "linux")]
        assert!(matches!(
            parse_browse_location("smb://user@host/share%20name"),
            Ok(BrowseLocation::Provider(uri)) if uri.path() == "/share%20name"
        ));
        #[cfg(windows)]
        for path in [r"\\.\PhysicalDrive0", r"\\host\pipe\name", r"C:\folder\..\other"] {
            assert!(parse_browse_location(path).is_err(), "{path}");
        }
    }

    #[test]
    fn provider_addresses_reject_ambiguous_or_credential_bearing_input() {
        for value in [
            "smb://",
            "smb:///share",
            "ftp:/host/path",
            "smb://user:secret@host/share",
            "smb://host/share?",
            "smb://host/share#",
            "smb://host/share%00child",
            "smb://host/share\nname",
            "https://host/share",
        ] {
            assert!(super::parse_network_location(value).is_err(), "{value:?}");
        }
        assert!(super::parse_network_location("smb://user@host/share%20name").is_ok());
    }

    #[test]
    fn launch_ids_are_bounded_and_remain_literal() {
        for id in [
            "example.desktop",
            "app name;$(literal)",
            r"C:\Program Files\App\app.exe",
        ] {
            assert!(super::validate_application_id(id).is_ok());
        }
        for id in ["", "app\0.exe", "app\n.exe", &"x".repeat(4097)] {
            assert!(super::validate_application_id(id).is_err());
        }
    }

    #[test]
    fn entry_names_cannot_escape_their_parent() {
        for value in ["", ".", "..", "a/b", "a/", "/absolute", "name\0suffix", &"x".repeat(65_537)] {
            assert!(validate_entry_name(value).is_err(), "{value:?}");
        }
        for value in ["name.txt", ".hidden", "space name", "name;$(literal)"] {
            assert!(validate_entry_name(value).is_ok(), "{value:?}");
        }
        #[cfg(unix)]
        assert!(validate_entry_name("back\\slash # café").is_ok());
        #[cfg(windows)]
        for value in [
            "a\\b",
            "CON",
            "nul.txt",
            "name:stream",
            "name.",
            "name ",
            "CONOUT$",
            "COM¹.txt",
            "LPT2 .txt",
        ] {
            assert!(validate_entry_name(value).is_err(), "{value:?}");
        }
    }
}
