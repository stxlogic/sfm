#[cfg(target_os = "linux")]
use base64::engine::general_purpose::STANDARD;
#[cfg(target_os = "linux")]
use base64::Engine;
#[cfg(target_os = "linux")]
use gio::prelude::*;
#[cfg(target_os = "linux")]
use gtk::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(target_os = "linux")]
use std::sync::mpsc::SyncSender;

const MAX_ACTIVE: usize = 4;
#[cfg(target_os = "linux")]
const MAX_ICON_BYTES: usize = 1024 * 1024;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "linux")]
const HOME_ICON: &str = "user-home";

#[cfg(target_os = "linux")]
const SPECIAL_FOLDERS: [(gio::glib::UserDirectory, &str); 8] = {
    use gio::glib::UserDirectory::*;
    [
        (Desktop, "user-desktop"),
        (Documents, "folder-documents"),
        (Downloads, "folder-download"),
        (Music, "folder-music"),
        (Pictures, "folder-pictures"),
        (PublicShare, "folder-publicshare"),
        (Templates, "folder-templates"),
        (Videos, "folder-videos"),
    ]
};

#[cfg(target_os = "linux")]
pub fn folder_icon_name(path: &std::path::Path) -> Option<&'static str> {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    static PATHS: OnceLock<Vec<(PathBuf, &'static str)>> = OnceLock::new();
    PATHS
        .get_or_init(|| {
            std::iter::once((gio::glib::home_dir(), HOME_ICON))
                .chain(SPECIAL_FOLDERS.into_iter().filter_map(|(directory, icon)| {
                    gio::glib::user_special_dir(directory).map(|path| (path, icon))
                }))
                .collect()
        })
        .iter()
        .find_map(|(directory, icon)| (path == directory).then_some(*icon))
}

#[cfg(target_os = "linux")]
thread_local! {
    static DESKTOP_SETTINGS: Option<gio::Settings> = super::system_theme::desktop_settings("icon-theme");
    static ICON_THEME: Option<gtk::IconTheme> = DESKTOP_SETTINGS.with(|settings| {
        if settings.is_none() {
            return gtk::IconTheme::default();
        }
        let theme = gtk::IconTheme::new();
        theme.set_screen(&gtk::gdk::Screen::default()?);
        Some(theme)
    });
}

#[cfg(target_os = "linux")]
pub fn watch_theme(app: &tauri::AppHandle) {
    use tauri::Emitter;

    ICON_THEME.with(|theme| {
        let Some(theme) = theme else { return };
        let app = app.clone();
        DESKTOP_SETTINGS.with(|settings| {
            if let Some(settings) = settings {
                let watched_theme = theme.clone();
                settings.connect_changed(Some("icon-theme"), move |settings, key| {
                    watched_theme.set_custom_theme(Some(settings.string(key).as_str()));
                    let _ = app.emit("icon-theme-changed", ());
                });
                theme.set_custom_theme(Some(settings.string("icon-theme").as_str()));
            } else {
                theme.connect_changed(move |_| {
                    let _ = app.emit("icon-theme-changed", ());
                });
            }
        });
    });
}

/**
 * A permit that allows an icon request to proceed.
 * The permit is released when it is dropped.
 */
pub struct IconPermit;

/**
 * Acquires an icon permit if the maximum number of active requests has not been reached.
 *
 * # Returns
 * * `Some(IconPermit)` if a permit was successfully acquired.
 * * `None` if the maximum number of active requests is already reached.
 */
impl IconPermit {
    pub fn acquire() -> Option<Self> {
        ACTIVE
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < MAX_ACTIVE).then_some(active + 1)
            })
            .ok()
            .map(|_| Self)
    }
}

/**
 * Releases the icon permit when it is dropped.
 */
impl Drop for IconPermit {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

/**
 * Validates a MIME content type string.
 *
 * # Arguments
 * * `value` - The content type string to validate.
 *
 * # Returns
 * * `true` if the content type is valid.
 * * `false` otherwise.
 */
pub fn valid_content_type(value: &str) -> bool {
    let Some((major, subtype)) = value.split_once('/') else {
        return false;
    };
    let valid_token = |token: &str| {
        token
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
            && token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&byte))
    };
    value.len() <= 255 && valid_token(major) && valid_token(subtype)
}

#[cfg(target_os = "linux")]
pub fn content_type_for_extension(extension: Option<&str>) -> Option<String> {
    let extension = extension.filter(|value| {
        !value.is_empty()
            && value.len() <= 64
            && value
                .chars()
                .all(|character| character.is_alphanumeric() || "_+-".contains(character))
    })?;
    let filename = format!("item.{extension}");
    Some(gio::content_type_guess(Some(filename), &[]).0.to_string())
}

/**
 * Requests an icon for the given content type and directory status.
 *
 * # Arguments
 * * `content_type` - The MIME content type of the file.
 * * `is_directory` - Whether the icon is for a directory.
 * * `sender` - A synchronous channel sender to send the resulting icon data URL.
 * * `permit` - An acquired `IconPermit` to ensure the request is allowed.
 */
#[cfg(target_os = "linux")]
pub fn request_icon(
    content_type: String,
    is_directory: bool,
    folder_icon: Option<String>,
    sender: SyncSender<Option<String>>,
    permit: IconPermit,
) {
    if !gtk::is_initialized_main_thread() {
        let _ = sender.send(None);
        return;
    }
    let Some(theme) = ICON_THEME.with(Clone::clone) else {
        let _ = sender.send(None);
        return;
    };
    let icon: gio::Icon = if is_directory {
        let name = folder_icon.as_deref().filter(|name| {
            *name == HOME_ICON || SPECIAL_FOLDERS.iter().any(|(_, icon)| name == icon)
        });
        gio::ThemedIcon::from_names(&[name.unwrap_or("folder"), "folder"]).upcast()
    } else {
        gio::content_type_get_icon(&content_type)
    };
    let Some(info) = theme.lookup_by_gicon(&icon, 48, gtk::IconLookupFlags::FORCE_SIZE) else {
        let _ = sender.send(None);
        return;
    };
    info.load_icon_async(None::<&gio::Cancellable>, move |result| {
        let _permit = permit;
        let encoded = result
            .ok()
            .and_then(|pixbuf| pixbuf.save_to_bufferv("png", &[]).ok())
            .filter(|bytes| bytes.len() <= MAX_ICON_BYTES)
            .map(|bytes| format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
        let _ = sender.send(encoded);
    });
}

/**
 * Tests for the icon manager.
 */
#[cfg(test)]
mod tests {
    use super::{valid_content_type, IconPermit, MAX_ACTIVE};

    #[cfg(target_os = "linux")]
    #[test]
    fn special_folder_icons_follow_the_configured_path() {
        let home = gio::glib::home_dir();
        assert_eq!(super::folder_icon_name(&home), Some("user-home"));
        assert_eq!(super::folder_icon_name(&home.join("ordinary/Documents")), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn guesses_icon_content_type_from_a_safe_extension() {
        assert_eq!(
            super::content_type_for_extension(Some("pdf")).as_deref(),
            Some("application/pdf")
        );
        assert_eq!(super::content_type_for_extension(Some("../pdf")), None);
    }

    #[test]
    fn accepts_only_bounded_literal_mime_types() {
        assert!(valid_content_type("application/vnd.example+json"));
        for value in [
            "",
            "text",
            "text/plain\0",
            "text/plain; charset=utf-8",
            "../file",
            &"x".repeat(256),
        ] {
            assert!(!valid_content_type(value), "{value:?}");
        }
    }

    #[test]
    fn native_icon_requests_are_bounded() {
        let permits: Vec<_> = (0..MAX_ACTIVE)
            .map(|_| IconPermit::acquire().unwrap())
            .collect();
        assert!(IconPermit::acquire().is_none());
        drop(permits);
        assert!(IconPermit::acquire().is_some());
    }
}
