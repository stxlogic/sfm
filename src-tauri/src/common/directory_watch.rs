use gio::prelude::*;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use tauri::{Emitter, WebviewWindow};

thread_local! {
    static MONITORS: RefCell<HashMap<String, gio::FileMonitor>> = RefCell::default();
}

#[derive(Clone, Serialize)]
struct DirectoryChange {
    path: String,
    renames: Vec<(String, String)>,
}

pub fn sync(window: &WebviewWindow, paths: Vec<String>) {
    let paths: HashSet<_> = paths.into_iter().collect();
    MONITORS.with(|state| {
        let mut monitors = state.borrow_mut();
        monitors.retain(|path, monitor| {
            if paths.contains(path) {
                true
            } else {
                monitor.cancel();
                false
            }
        });
        for path in paths {
            if monitors.contains_key(&path) {
                continue;
            }
            // GVFS mounts do not consistently deliver directory change events through FUSE.
            if Path::new(&path)
                .components()
                .any(|part| part.as_os_str() == "gvfs" || part.as_os_str() == ".gvfs")
            {
                continue;
            }
            let directory = gio::File::for_path(&path);
            let Ok(monitor) = directory
                .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
            else {
                continue;
            };
            let pending = Rc::new(RefCell::new(None::<Vec<(String, String)>>));
            let watched_path = path.clone();
            let window = window.clone();
            monitor.connect_changed(move |monitor, file, other, event| {
                let mut batch = pending.borrow_mut();
                let first = batch.is_none();
                let renames = batch.get_or_insert_with(Vec::new);
                if event == gio::FileMonitorEvent::Renamed && renames.len() < 64 {
                    if let (Some(from), Some(to)) = (file.path(), other.and_then(gio::File::path)) {
                        if from.parent() == Some(Path::new(&watched_path))
                            && to.parent() == from.parent()
                        {
                            if let (Ok(from), Ok(to)) = (
                                from.into_os_string().into_string(),
                                to.into_os_string().into_string(),
                            ) {
                                renames.push((from, to));
                            }
                        }
                    }
                }
                if first {
                    let pending = Rc::clone(&pending);
                    let path = watched_path.clone();
                    let monitor = monitor.clone();
                    let window = window.clone();
                    gtk::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(120),
                        move || {
                            let renames = pending.borrow_mut().take().unwrap_or_default();
                            if !monitor.is_cancelled() {
                                let _ = window
                                    .emit("directory-changed", DirectoryChange { path, renames });
                            }
                        },
                    );
                }
            });
            monitors.insert(path, monitor);
        }
    });
}
