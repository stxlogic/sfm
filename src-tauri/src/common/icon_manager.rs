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
    sender: SyncSender<Option<String>>,
    permit: IconPermit,
) {
    if !gtk::is_initialized_main_thread() {
        let _ = sender.send(None);
        return;
    }
    let Some(theme) = gtk::IconTheme::default() else {
        let _ = sender.send(None);
        return;
    };
    let icon: gio::Icon = if is_directory {
        gio::ThemedIcon::new("folder").upcast()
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
