use gio::prelude::*;
use gtk::glib::{self, ControlFlow, MainContext, MainLoop, Priority};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    OnceLock,
};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

thread_local! {
    static MONITORS: RefCell<HashMap<String, HashMap<String, DirectoryWatch>>> = RefCell::default();
}

enum DirectoryWatch {
    Monitor(gio::FileMonitor),
    Poll(glib::JoinHandle<()>),
}

impl Drop for DirectoryWatch {
    fn drop(&mut self) {
        match self {
            Self::Monitor(monitor) => {
                monitor.cancel();
            }
            Self::Poll(task) => task.abort(),
        }
    }
}

#[derive(Clone, Serialize)]
struct DirectoryChange {
    path: String,
    renames: Vec<(String, String)>,
}

pub fn sync(window: &WebviewWindow, paths: Vec<String>, revision: std::sync::Arc<AtomicU64>) {
    let app = window.app_handle().clone();
    let label = window.label().to_owned();
    let request = revision.fetch_add(1, Ordering::AcqRel) + 1;
    let mut paths = Some(paths);
    post(move || {
        if request == revision.load(Ordering::Acquire) && app.get_webview_window(&label).is_some() {
            update(
                &app,
                &label,
                paths.take().unwrap_or_default(),
                request,
                &revision,
            );
        }
    });
}

pub fn clear(label: &str, revision: std::sync::Arc<AtomicU64>) {
    revision.fetch_add(1, Ordering::AcqRel);
    let label = label.to_owned();
    post(move || {
        MONITORS.with(|state| state.borrow_mut().remove(&label));
    });
}

fn post(mut callback: impl FnMut() + Send + 'static) {
    // GIO monitor creation can block on a provider. Own the monitors and their event loop
    // on a worker so refreshing subscriptions does not block the GTK thread.
    static CONTEXT: OnceLock<MainContext> = OnceLock::new();
    let context = CONTEXT.get_or_init(|| {
        let context = MainContext::new();
        let worker = context.clone();
        std::thread::spawn(move || {
            worker
                .with_thread_default(|| MainLoop::new(Some(&worker), false).run())
                .expect("Directory watch context is private to its worker");
        });
        context
    });
    glib::idle_source_new(None, Priority::DEFAULT, move || {
        callback();
        ControlFlow::Break
    })
    .attach(Some(context));
}

fn is_gvfs_path(path: &Path) -> bool {
    path.starts_with(glib::user_runtime_dir().join("gvfs"))
        || path.starts_with(glib::home_dir().join(".gvfs"))
}

fn update(app: &AppHandle, label: &str, paths: Vec<String>, request: u64, revision: &AtomicU64) {
    let paths: HashSet<_> = paths.into_iter().collect();
    let mut mounts = Vec::new();
    if paths.iter().any(|path| is_gvfs_path(Path::new(path))) {
        for mount in gio::VolumeMonitor::get().mounts() {
            let root = mount.root();
            if root.has_uri_scheme("file") {
                continue;
            }
            if let Some(path) = root.path().or_else(|| mount.default_location().path()) {
                mounts.push((path, root));
            }
        }
    }
    MONITORS.with(|state| {
        let mut state = state.borrow_mut();
        let monitors = state.entry(label.to_owned()).or_default();
        monitors.retain(|path, _| paths.contains(path));
        for path in paths {
            if request != revision.load(Ordering::Acquire) {
                break;
            }
            if monitors.contains_key(&path) {
                continue;
            }
            let local = Path::new(&path);
            let gvfs = is_gvfs_path(local);
            let directory = if !local.is_absolute() {
                Some(gio::File::for_uri(&path))
            } else if gvfs {
                mounts
                    .iter()
                    .filter_map(|(mount, directory)| {
                        local
                            .strip_prefix(mount)
                            .ok()
                            .map(|relative| (mount, directory, relative))
                    })
                    .max_by_key(|(mount, _, _)| mount.as_os_str().len())
                    .map(|(_, directory, relative)| directory.resolve_relative_path(relative))
            } else {
                Some(gio::File::for_path(&path))
            };
            let remote = !local.is_absolute() || gvfs;
            let monitor = directory.and_then(|directory| {
                let monitor = if remote {
                    super::libfs::with_provider_timeout(|cancel| {
                        directory
                            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, Some(cancel))
                    })
                } else {
                    directory.monitor_directory(
                        gio::FileMonitorFlags::WATCH_MOVES,
                        gio::Cancellable::NONE,
                    )
                }
                .ok()?;
                watch_changes(
                    app.clone(),
                    label.to_owned(),
                    path.clone(),
                    &directory,
                    &monitor,
                );
                Some(DirectoryWatch::Monitor(monitor))
            });
            if let Some(monitor) = monitor {
                monitors.insert(path, monitor);
            } else if remote {
                // Some remote backends, including SMB, do not provide directory monitors.
                let app = app.clone();
                let label = label.to_owned();
                let watched_path = path.clone();
                let task = MainContext::ref_thread_default().spawn_local(async move {
                    loop {
                        glib::timeout_future(Duration::from_secs(10)).await;
                        let change = DirectoryChange {
                            path: watched_path.clone(),
                            renames: Vec::new(),
                        };
                        let _ = app.emit_to(label.as_str(), "directory-changed", change);
                    }
                });
                monitors.insert(path, DirectoryWatch::Poll(task));
            }
        }
    });
}

fn watch_changes(
    app: AppHandle,
    label: String,
    path: String,
    directory: &gio::File,
    monitor: &gio::FileMonitor,
) {
    let pending = Rc::new(RefCell::new(None::<Vec<(String, String)>>));
    let directory = directory.clone();
    monitor.connect_changed(move |monitor, file, other, event| {
        let mut batch = pending.borrow_mut();
        let first = batch.is_none();
        let renames = batch.get_or_insert_with(Vec::new);
        if event == gio::FileMonitorEvent::Renamed && renames.len() < 64 {
            if let Some(pair) = rename_paths(&path, &directory, file, other) {
                renames.push(pair);
            }
        }
        if first {
            let pending = Rc::clone(&pending);
            let path = path.clone();
            let monitor = monitor.clone();
            let app = app.clone();
            let label = label.clone();
            MainContext::ref_thread_default().spawn_local(async move {
                glib::timeout_future(Duration::from_millis(120)).await;
                let renames = pending.borrow_mut().take().unwrap_or_default();
                if !monitor.is_cancelled() {
                    let _ = app.emit_to(
                        label.as_str(),
                        "directory-changed",
                        DirectoryChange { path, renames },
                    );
                }
            });
        }
    });
}

fn rename_paths(
    path: &str,
    directory: &gio::File,
    from: &gio::File,
    to: Option<&gio::File>,
) -> Option<(String, String)> {
    let child = |file: &gio::File| {
        if !file.parent().is_some_and(|parent| parent.equal(directory)) {
            return None;
        }
        if Path::new(path).is_absolute() {
            let relative: PathBuf = directory.relative_path(file)?;
            Path::new(path)
                .join(relative)
                .into_os_string()
                .into_string()
                .ok()
        } else {
            Some(file.uri().to_string())
        }
    };
    Some((child(from)?, child(to?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_rename_pairs_preserve_escaped_names_and_exclude_other_folders() {
        let path = "dav://example.invalid/docs";
        let directory = gio::File::for_uri(path);
        let from = directory.child("Before #1.txt");
        let to = directory.child("After 1.txt");
        assert_eq!(
            rename_paths(path, &directory, &from, Some(&to)),
            Some((
                format!("{path}/Before%20%231.txt"),
                format!("{path}/After%201.txt")
            ))
        );
        let elsewhere = directory.child("nested").child("After 1.txt");
        assert!(rename_paths(path, &directory, &from, Some(&elsewhere)).is_none());
        assert!(rename_paths(path, &directory, &from, None).is_none());
    }
}
