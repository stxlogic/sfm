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
use tauri::{Emitter, WebviewWindow};

thread_local! {
    static MONITORS: RefCell<HashMap<String, DirectoryWatch>> = RefCell::default();
}

static REQUEST: AtomicU64 = AtomicU64::new(0);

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

pub fn sync(window: WebviewWindow, paths: Vec<String>) {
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
    let request = REQUEST.fetch_add(1, Ordering::AcqRel) + 1;
    let mut paths = Some(paths);
    glib::idle_source_new(None, Priority::DEFAULT, move || {
        if request == REQUEST.load(Ordering::Acquire) {
            update(&window, paths.take().unwrap_or_default(), request);
        }
        ControlFlow::Break
    })
    .attach(Some(context));
}

fn is_gvfs_path(path: &Path) -> bool {
    path.starts_with(glib::user_runtime_dir().join("gvfs"))
        || path.starts_with(glib::home_dir().join(".gvfs"))
}

fn update(window: &WebviewWindow, paths: Vec<String>, request: u64) {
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
        let mut monitors = state.borrow_mut();
        monitors.retain(|path, _| paths.contains(path));
        for path in paths {
            if request != REQUEST.load(Ordering::Acquire) {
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
                watch_changes(window.clone(), path.clone(), &directory, &monitor);
                Some(DirectoryWatch::Monitor(monitor))
            });
            if let Some(monitor) = monitor {
                monitors.insert(path, monitor);
            } else if remote {
                // Some remote backends, including SMB, do not provide directory monitors.
                let window = window.clone();
                let watched_path = path.clone();
                let task = MainContext::ref_thread_default().spawn_local(async move {
                    loop {
                        glib::timeout_future(Duration::from_secs(10)).await;
                        let change = DirectoryChange {
                            path: watched_path.clone(),
                            renames: Vec::new(),
                        };
                        let _ = window.emit("directory-changed", change);
                    }
                });
                monitors.insert(path, DirectoryWatch::Poll(task));
            }
        }
    });
}

fn watch_changes(
    window: WebviewWindow,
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
            let window = window.clone();
            MainContext::ref_thread_default().spawn_local(async move {
                glib::timeout_future(Duration::from_millis(120)).await;
                let renames = pending.borrow_mut().take().unwrap_or_default();
                if !monitor.is_cancelled() {
                    let _ = window.emit("directory-changed", DirectoryChange { path, renames });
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
