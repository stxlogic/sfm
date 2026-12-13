pub mod devices;
#[cfg(target_os = "linux")]
pub mod directory_watch;
#[cfg(windows)]
#[path = "windows_directory_watch.rs"]
pub mod directory_watch;
pub mod file_metadata;
pub mod filesystem;
#[cfg(any(target_os = "linux", windows))]
pub mod icon_manager;
#[cfg(windows)]
pub mod windows_icon;
pub mod libfs;
pub mod operation_queue;

pub mod image_preview;
mod preview_cache;
pub mod preview_worker;
#[cfg(target_os = "linux")]
mod video_preview;
pub mod search;
#[cfg(target_os = "linux")]
pub mod system_theme;

pub mod config;

#[cfg(target_os = "linux")]
pub mod recent;

#[cfg(windows)]
pub mod windows_network;
#[cfg(windows)]
pub mod windows_shell;
