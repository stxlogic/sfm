use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
    sync::Mutex,
};

pub type Values = BTreeMap<String, String>;
pub type NetworkProfiles = BTreeMap<String, bool>;

pub fn network_profiles(value: &str) -> serde_json::Result<NetworkProfiles> {
    serde_json::from_str(value).or_else(|_| {
        serde_json::from_str::<Vec<String>>(value).map(|addresses| {
            addresses
                .into_iter()
                .map(|address| (address, false))
                .collect()
        })
    })
}

fn valid_profile(address: &str) -> bool {
    crate::parse_network_location(address).is_ok_and(|url| url.scheme() != "mtp")
}

const MAX_BYTES: usize = 8 * 1024 * 1024;
const FIRST_RUN_VIEW_DEFAULTS: &[(&str, &str)] = &[
    ("sfm.view.groupBy", "Date Modified"),
    ("sfm.view.sort", "mtime:desc"),
    ("sfm.view.showTabToolbar", "true"),
];
const KEYS: &[&str] = &[
    "sfm.view.showHidden",
    "sfm.view.layout",
    "sfm.view.groupBy",
    "sfm.view.sort",
    "sfm.view.theme",
    "sfm.view.gridIconSize",
    "sfm.view.listIconSize",
    "sfm.view.gridColumns",
    "sfm.view.listColumns",
    "sfm.view.sidebarWidth",
    "sfm.view.sidebarExpanded",
    "sfm.view.workspaceExpanded",
    "sfm.view.remoteExpanded",
    "sfm.view.devicesExpanded",
    "sfm.view.showTabToolbar",
    "sfm.view.showRemoteFolderSizes",
    "sfm.view.ctrlWheelResizeIcons",
    "sfm.session.v1",
    "sfm.workspace.v1",
    "sfm.deviceLabels",
    "sfm.folderApps",
    "sfm.import.electron",
    "sfm.network.profiles",
];

#[derive(Default)]
pub struct Config(Mutex<()>);

fn valid(key: &str, value: &str) -> bool {
    if !KEYS.contains(&key) || value.len() > 1024 * 1024 {
        return false;
    }
    match key {
        "sfm.session.v1" => serde_json::from_str::<serde_json::Value>(value)
            .is_ok_and(|value| value["version"] == 1 && value["tabs"].is_array()),
        "sfm.workspace.v1" | "sfm.view.gridColumns" | "sfm.view.listColumns" => {
            serde_json::from_str::<serde_json::Value>(value).is_ok_and(|value| value.is_array())
        }
        "sfm.folderApps" => {
            serde_json::from_str::<BTreeMap<String, crate::AssociatedApp>>(value).is_ok()
        }
        "sfm.deviceLabels" => serde_json::from_str::<BTreeMap<String, String>>(value).is_ok(),
        "sfm.network.profiles" => network_profiles(value)
            .is_ok_and(|profiles| profiles.keys().all(|address| valid_profile(address))),
        "sfm.view.showTabToolbar"
        | "sfm.view.showRemoteFolderSizes"
        | "sfm.view.ctrlWheelResizeIcons"
        | "sfm.view.sidebarExpanded"
        | "sfm.view.workspaceExpanded"
        | "sfm.view.remoteExpanded"
        | "sfm.view.devicesExpanded" => matches!(value, "true" | "false"),
        _ => value.len() <= 128,
    }
}

fn read(path: &Path) -> io::Result<Values> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::other("Settings file is too large"));
    }
    let mut document: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    // Older builds validated the JSON shape only. Repair mixed profiles even
    // after first-run import, preserving unrelated settings in the document.
    if let Some(stored) = document.get_mut("sfm.network.profiles") {
        let mut profiles = stored
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| stored.clone());
        match &mut profiles {
            serde_json::Value::Object(map) => {
                map.retain(|address, flag| flag.is_boolean() && valid_profile(address))
            }
            serde_json::Value::Array(list) => {
                list.retain(|item| item.as_str().is_some_and(valid_profile))
            }
            _ => profiles = serde_json::json!({}),
        }
        if profiles != *stored {
            *stored = profiles;
            write_document(path, &document)?;
        }
    }
    Ok(document
        .into_iter()
        .filter_map(|(key, value)| {
            let value = match value {
                serde_json::Value::String(value) => value,
                value => value.to_string(),
            };
            valid(&key, &value).then_some((key, value))
        })
        .collect())
}

fn write(path: &Path, values: &Values) -> io::Result<()> {
    let document: BTreeMap<_, _> = values
        .iter()
        .map(|(key, value)| {
            let stored = match key.as_str() {
                "sfm.session.v1"
                | "sfm.workspace.v1"
                | "sfm.deviceLabels"
                | "sfm.folderApps"
                | "sfm.network.profiles"
                | "sfm.view.gridColumns"
                | "sfm.view.listColumns" => {
                    serde_json::from_str(value).expect("Validated structured setting")
                }
                _ => serde_json::Value::String(value.clone()),
            };
            (key.clone(), stored)
        })
        .collect();
    write_document(path, &document)
}

fn write_document(path: &Path, document: &BTreeMap<String, serde_json::Value>) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(document)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::other("Settings file is too large"));
    }
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing settings directory"))?,
    )?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

impl Config {
    #[cfg(target_os = "linux")]
    pub fn folder_app(
        &self,
        settings: &Path,
        folder: &str,
    ) -> io::Result<Option<crate::AssociatedApp>> {
        let _lock = self.0.lock().unwrap();
        let values = read(settings)?;
        let Some(apps) = values.get("sfm.folderApps") else {
            return Ok(None);
        };
        Ok(serde_json::from_str::<BTreeMap<String, crate::AssociatedApp>>(apps)?.remove(folder))
    }

    #[cfg(target_os = "linux")]
    pub fn set_folder_app(
        &self,
        settings: &Path,
        folder: &str,
        app: Option<&crate::AssociatedApp>,
    ) -> io::Result<()> {
        let _lock = self.0.lock().unwrap();
        let mut values = read(settings)?;
        let mut apps: BTreeMap<String, crate::AssociatedApp> =
            serde_json::from_str(values.get("sfm.folderApps").map_or("{}", String::as_str))?;
        if let Some(app) = app {
            apps.insert(folder.to_owned(), app.clone());
        } else {
            apps.remove(folder);
        }
        let value = serde_json::to_string(&apps)?;
        if !valid("sfm.folderApps", &value) {
            return Err(io::Error::other(
                "Folder preferences exceed the settings limit",
            ));
        }
        values.insert("sfm.folderApps".into(), value);
        write(settings, &values)
    }

    pub fn load(
        &self,
        path: &Path,
        legacy: Values,
        import: impl FnOnce(&mut Values) -> io::Result<()>,
    ) -> io::Result<Values> {
        let _lock = self.0.lock().unwrap();
        let (mut values, first_run) = match read(path) {
            Ok(values) if values.contains_key("sfm.import.electron") => return Ok(values),
            Ok(values) => (values, false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (legacy, true),
            Err(error) => return Err(error),
        };
        values.retain(|key, value| valid(key, value));
        import(&mut values)?;
        values.retain(|key, value| valid(key, value));
        if first_run {
            for &(key, value) in FIRST_RUN_VIEW_DEFAULTS {
                values
                    .entry(key.to_owned())
                    .or_insert_with(|| value.to_owned());
            }
        }
        values.insert("sfm.import.electron".into(), "true".into());
        write(path, &values)?;
        Ok(values)
    }

    pub fn save(&self, path: &Path, key: String, value: String) -> io::Result<()> {
        if key == "sfm.folderApps" || !valid(&key, &value) {
            return Err(io::Error::other("Invalid settings value"));
        }
        let _lock = self.0.lock().unwrap();
        let mut values = read(path)?;
        if values.get(&key) == Some(&value) {
            return Ok(());
        }
        values.insert(key, value);
        write(path, &values)
    }
}

pub fn read_electron_json(path: &Path, max_bytes: usize) -> Option<serde_json::Value> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= max_bytes)
        .then(|| serde_json::from_slice(&bytes).ok())
        .flatten()
}

pub fn read_electron(directory: &Path) -> (Values, Option<(u32, u32)>) {
    let json = |path: &Path| read_electron_json(path, MAX_BYTES);
    let settings = json(&directory.join("settings.json")).unwrap_or_default();
    let schema = &settings["schema"]["properties"];
    let view = |key: &str| &schema["Default View"]["properties"][key]["default"];
    let icons = |key: &str| &schema["Icons"]["properties"][key]["default"];
    let mut values = Values::new();
    let mut set = |key: &str, value: &str| {
        values.insert(format!("sfm.view.{key}"), value.to_owned());
    };
    match view("View").as_str().or_else(|| settings["view"].as_str()) {
        Some("list_view") => set("layout", "list"),
        Some("grid_view") => set("layout", "grid"),
        _ => {}
    }
    for (key, target, allowed) in [
        (
            "Theme",
            "theme",
            &["system", "light", "dark", "modern-light", "modern-dark"][..],
        ),
        (
            "Group By",
            "groupBy",
            &["None", "Type", "Date Modified", "Size"][..],
        ),
    ] {
        if let Some(value) = view(key)
            .as_str()
            .or_else(|| {
                settings["group_by"]
                    .as_str()
                    .filter(|_| target == "groupBy")
            })
            .filter(|value| allowed.contains(value))
        {
            set(target, value);
        }
    }
    for (key, fallback, target) in [
        ("Show Hidden", "show_hidden", "showHidden"),
        ("Show Tab Toolbar", "show_tab_toolbar", "showTabToolbar"),
        (
            "Show Remote Folder Sizes",
            "show_remote_folder_sizes",
            "showRemoteFolderSizes",
        ),
    ] {
        if let Some(value) = view(key).as_bool().or_else(|| settings[fallback].as_bool()) {
            set(target, if value { "true" } else { "false" });
        }
    }
    if let Some(value) = icons("Ctrl+Wheel Resize Icons").as_bool() {
        set("ctrlWheelResizeIcons", if value { "true" } else { "false" });
    }
    for (key, fallback, target) in [
        ("Grid Icon Size", "icon_size", "gridIconSize"),
        ("List Icon Size", "list_icon_size", "listIconSize"),
    ] {
        let value = icons(key)
            .as_str()
            .map(str::to_owned)
            .or_else(|| settings[fallback].as_u64().map(|n| n.to_string()));
        if let Some(value) =
            value.filter(|v| matches!(v.as_str(), "16" | "24" | "32" | "48" | "64" | "96" | "128"))
        {
            set(target, &value);
        }
    }
    let sort = view("Sort By")
        .as_str()
        .or_else(|| settings["sort_by"].as_str());
    let direction = view("Sort Direction")
        .as_str()
        .or_else(|| settings["sort_direction"].as_str());
    if let (
        Some(
            sort @ ("name" | "location" | "size" | "mtime" | "ctime" | "atime" | "type" | "count"),
        ),
        Some(direction @ ("asc" | "desc")),
    ) = (sort, direction)
    {
        set("sort", &format!("{sort}:{direction}"));
    }
    let columns = [
        "name", "location", "size", "mtime", "ctime", "atime", "type", "count",
    ];
    for (group, target) in [
        ("List View Columns", "listColumns"),
        ("Grid View Columns", "gridColumns"),
    ] {
        let column_schema = &schema[group]["properties"];
        let legacy = &settings["columns"];
        if column_schema.is_object() || (target == "listColumns" && legacy.is_object()) {
            let selected: Vec<_> = columns
                .into_iter()
                .filter(|key| {
                    *key == "name"
                        || column_schema[*key]["default"].as_bool().or_else(|| {
                            (target == "listColumns")
                                .then(|| legacy[*key].as_bool())
                                .flatten()
                        }) == Some(true)
                })
                .collect();
            set(target, &serde_json::to_string(&selected).unwrap());
        }
    }
    if let Some(items) =
        json(&directory.join("workspace.json")).and_then(|value| value.as_array().cloned())
    {
        let shortcuts: Vec<_> = items
            .iter()
            .filter_map(|item| {
                let path = item["href"].as_str()?;
                let name = item["name"].as_str()?;
                let is_directory = item["is_dir"].as_bool()?;
                if crate::validate_local_path(path).is_err()
                    || name.is_empty()
                    || name.contains('\0')
                {
                    return None;
                }
                Some(serde_json::json!({"path": path, "name": name, "isDirectory": is_directory}))
            })
            .collect();
        if !shortcuts.is_empty() {
            let value = serde_json::to_string(&shortcuts).unwrap();
            if valid("sfm.workspace.v1", &value) {
                values.insert("sfm.workspace.v1".into(), value);
            }
        }
    }
    let dimensions = json(&directory.join("window.json")).and_then(|value| {
        let width = value["window"]["width"].as_u64()?.try_into().ok()?;
        let height = value["window"]["height"].as_u64()?.try_into().ok()?;
        ((760..=16_384).contains(&width) && (520..=16_384).contains(&height))
            .then_some((width, height))
    });
    (values, dimensions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_expansion_round_trips_through_settings() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let config = Config::default();
        let key = "sfm.view.sidebarExpanded";
        let loaded = config.load(&path, Values::new(), |_| Ok(())).unwrap();
        assert!(!loaded.contains_key(key));
        for value in ["false", "true"] {
            config.save(&path, key.into(), value.into()).unwrap();
            let loaded = Config::default()
                .load(&path, Values::new(), |_| Ok(()))
                .unwrap();
            assert_eq!(loaded[key], value);
        }
        assert!(config.save(&path, key.into(), "invalid".into()).is_err());
        assert_eq!(read(&path).unwrap()[key], "true");
    }

    #[test]
    fn saved_profiles_reject_credentials_and_clean_existing_settings() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let config = Config::default();
        let key = "sfm.network.profiles";
        config.load(&path, Values::new(), |_| Ok(())).unwrap();
        let safe = "sftp://user%40example.org@host:2222/docs";
        let valid = serde_json::json!({safe: true}).to_string();
        config.save(&path, key.into(), valid.clone()).unwrap();
        assert_eq!(read(&path).unwrap()[key], valid);
        for profiles in [
            r#"{"smb://user:secret@host/share":true}"#,
            r#"["ftp://host/path?password=secret"]"#,
            r#"{"sftp://host":{"password":"secret"}}"#,
            r#"["https://host/path"]"#,
        ] {
            assert!(config.save(&path, key.into(), profiles.into()).is_err());
            assert_eq!(read(&path).unwrap()[key], valid);
        }
        for profiles in [
            serde_json::json!({safe: true, "smb://user:secret@host/share": false, "ftp://host": {"password":"secret"}}),
            serde_json::json!([safe, "dav://host/share#secret"]),
        ] {
            let original = serde_json::json!({"sfm.import.electron":"true", "sfm.view.theme":"dark", (key):profiles});
            fs::write(&path, original.to_string()).unwrap();
            let loaded = config
                .load(&path, Values::new(), |_| panic!("already imported"))
                .unwrap();
            assert_eq!(loaded["sfm.view.theme"], "dark");
            let saved = network_profiles(&loaded[key]).unwrap();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[safe], profiles.is_object());
            let clean = fs::read_to_string(&path).unwrap();
            assert!(!clean.contains("secret"));
            assert!(clean.contains(safe));
            assert!(config
                .save(&path, key.into(), r#"["smb://u:secret@host/share"]"#.into())
                .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), clean);
        }
    }

    #[test]
    fn imports_supported_electron_settings_once_without_writing_the_source() {
        let path = std::env::temp_dir().join(format!("efm-import-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        let electron = path.join("electron");
        fs::create_dir(&electron).unwrap();
        let file = electron.join("settings.json");
        let legacy = br#"{"view":"list_view","group_by":"Type","sort_by":"size","sort_direction":"asc","icon_size":64,"show_hidden":false,"show_tab_toolbar":false,"terminal":"ignored"}"#;
        fs::write(&file, legacy).unwrap();
        let workspace_path = std::env::temp_dir().join("shortcut");
        fs::write(
            electron.join("workspace.json"),
            serde_json::to_vec(&serde_json::json!([
                {"href": workspace_path, "name": "Shortcut", "is_dir": true},
                {"href": "https://example.org", "name": "Invalid", "is_dir": false}
            ]))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            electron.join("window.json"),
            br#"{"window":{"width":1160,"height":760,"x":5,"y":5}}"#,
        )
        .unwrap();
        let (values, size) = read_electron(&electron);
        assert_eq!(size, Some((1160, 760)));
        assert_eq!(values["sfm.view.layout"], "list");
        assert_eq!(values["sfm.view.sort"], "size:asc");
        assert_eq!(values["sfm.view.gridIconSize"], "64");
        assert_eq!(values["sfm.view.showHidden"], "false");
        assert!(!values["sfm.workspace.v1"].contains("example.org"));
        let settings = path.join("settings.json");
        let config = Config::default();
        let current = Values::from([("sfm.view.theme".into(), "light".into())]);
        let merged = config
            .load(&settings, current.clone(), |settings| {
                settings.extend(values.clone());
                Ok(())
            })
            .unwrap();
        assert_eq!(merged["sfm.view.theme"], "light");
        assert_eq!(merged["sfm.view.layout"], "list");
        assert_eq!(merged["sfm.view.groupBy"], "Type");
        assert_eq!(merged["sfm.view.sort"], "size:asc");
        assert_eq!(merged["sfm.view.showTabToolbar"], "false");
        assert_eq!(
            Config::default()
                .load(&settings, Values::new(), |_| panic!("Import ran again"))
                .unwrap(),
            merged
        );
        let no_source = path.join("no-source.json");
        let initialized = config
            .load(&no_source, current.clone(), |_| Ok(()))
            .unwrap();
        assert_eq!(initialized["sfm.view.groupBy"], "Date Modified");
        assert_eq!(initialized["sfm.view.sort"], "mtime:desc");
        assert_eq!(initialized["sfm.view.showTabToolbar"], "true");
        assert_eq!(
            config
                .load(&no_source, Values::new(), |_| panic!("Import ran again"))
                .unwrap(),
            initialized
        );
        let existing = path.join("existing.json");
        write(&existing, &current).unwrap();
        let migrated = config.load(&existing, Values::new(), |_| Ok(())).unwrap();
        assert!(!migrated.contains_key("sfm.view.groupBy"));
        assert_eq!(fs::read(file).unwrap(), legacy);
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn migrates_once_and_keeps_unrelated_values_on_save() {
        let directory = std::env::temp_dir().join(format!(
            "sfm-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = directory.join("settings.json");
        let config = Config::default();
        let legacy = Values::from([
            ("sfm.view.theme".into(), "dark".into()),
            ("sfm.workspace.v1".into(), "[]".into()),
            ("unrelated".into(), "ignored".into()),
        ]);
        assert_eq!(
            config
                .load(&path, legacy.clone(), |_| Ok(()))
                .unwrap()
                .len(),
            6
        );
        config
            .save(&path, "sfm.view.theme".into(), "light".into())
            .unwrap();
        let device_labels = r#"{"/media/phone":"Samsung S21"}"#;
        config
            .save(&path, "sfm.deviceLabels".into(), device_labels.into())
            .unwrap();
        let current = Config::default()
            .load(&path, legacy, |_| panic!("Import ran again"))
            .unwrap();
        assert_eq!(current["sfm.view.theme"], "light");
        assert_eq!(current["sfm.workspace.v1"], "[]");
        assert_eq!(current["sfm.deviceLabels"], device_labels);
        assert!(config
            .save(&path, "sfm.workspace.v1".into(), "not json".into())
            .is_err());
        assert_eq!(read(&path).unwrap(), current);
        fs::write(&path, b"damaged").unwrap();
        assert!(config
            .load(&path, Values::new(), |_| panic!(
                "Damaged settings were overwritten"
            ))
            .is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        fs::remove_dir_all(directory).unwrap();
    }
}
