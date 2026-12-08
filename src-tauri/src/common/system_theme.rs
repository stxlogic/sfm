use gio::prelude::*;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

const KEY: &str = "color-scheme";
static PREFERENCE: Mutex<Option<&'static str>> = Mutex::new(None);

thread_local! {
    static SETTINGS: Option<gio::Settings> = desktop_settings(KEY);
}

pub(super) fn desktop_settings(key: &str) -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    schema.has_key(key)
        .then(|| gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None))
}

fn color_scheme(settings: &gio::Settings) -> Option<&'static str> {
    match settings.string(KEY).as_str() {
        "prefer-dark" => Some("dark"),
        "prefer-light" => Some("light"),
        _ => None,
    }
}

pub fn preference() -> Option<&'static str> {
    *PREFERENCE.lock().unwrap()
}

pub fn watch(app: &AppHandle) {
    SETTINGS.with(|settings| {
        let Some(settings) = settings else { return };
        let app = app.clone();
        settings.connect_changed(Some(KEY), move |settings, _| {
            let preference = color_scheme(settings);
            *PREFERENCE.lock().unwrap() = preference;
            let _ = app.emit("system-theme-changed", preference);
        });
        *PREFERENCE.lock().unwrap() = color_scheme(settings);
    });
}
