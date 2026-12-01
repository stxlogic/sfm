use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
    sync::Mutex,
};

pub type Values = BTreeMap<String, String>;
const MAX_BYTES: usize = 8 * 1024 * 1024;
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
    "sfm.view.showTabToolbar",
    "sfm.view.showRemoteFolderSizes",
    "sfm.view.ctrlWheelResizeIcons",
    "sfm.session.v1",
    "sfm.workspace.v1",
    "sfm.deviceLabels",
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
        "sfm.deviceLabels" => serde_json::from_str::<BTreeMap<String, String>>(value).is_ok(),
        "sfm.view.showTabToolbar" | "sfm.view.showRemoteFolderSizes" | "sfm.view.ctrlWheelResizeIcons" => {
            matches!(value, "true" | "false")
        }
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
    let document: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&bytes).map_err(io::Error::other)?;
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
                | "sfm.view.gridColumns"
                | "sfm.view.listColumns" => {
                    serde_json::from_str(value).expect("Validated structured setting")
                }
                _ => serde_json::Value::String(value.clone()),
            };
            (key, stored)
        })
        .collect();
    let bytes = serde_json::to_vec_pretty(&document)?;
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
    pub fn load(&self, path: &Path, mut legacy: Values) -> io::Result<Values> {
        let _lock = self.0.lock().unwrap();
        match read(path) {
            Ok(values) => Ok(values),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                legacy.retain(|key, value| valid(key, value));
                write(path, &legacy)?;
                Ok(legacy)
            }
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path, key: String, value: String) -> io::Result<()> {
        if !valid(&key, &value) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(config.load(&path, legacy.clone()).unwrap().len(), 2);
        config
            .save(&path, "sfm.view.theme".into(), "light".into())
            .unwrap();
        let device_labels = r#"{"/media/phone":"Samsung S21"}"#;
        config
            .save(&path, "sfm.deviceLabels".into(), device_labels.into())
            .unwrap();
        let current = Config::default().load(&path, legacy).unwrap();
        assert_eq!(current["sfm.view.theme"], "light");
        assert_eq!(current["sfm.workspace.v1"], "[]");
        assert_eq!(current["sfm.deviceLabels"], device_labels);
        assert!(config
            .save(&path, "sfm.workspace.v1".into(), "not json".into())
            .is_err());
        assert_eq!(read(&path).unwrap(), current);
        fs::write(&path, b"damaged").unwrap();
        assert!(config.load(&path, Values::new()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        fs::remove_dir_all(directory).unwrap();
    }
}
