use gio::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const ATTRS: &str = "standard::name,id::file,trash::orig-path,trash::deletion-date";
const FLAGS: gio::FileQueryInfoFlags = gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS;

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Record {
    original: String,
    id: String,
    uri: String,
    date: String,
    parent_id: String,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    completed: Vec<String>,
    errors: Vec<String>,
    can_undo: bool,
}

fn file_id(path: &Path) -> Result<String, String> {
    gio::File::for_path(path)
        .query_info("id::file", FLAGS, gio::Cancellable::NONE)
        .map_err(|e| e.to_string())?
        .attribute_string("id::file")
        .map(|id| id.to_string())
        .ok_or_else(|| "File identity unavailable".into())
}

fn inventory(wanted: &HashMap<String, (String, String)>) -> Result<Vec<Record>, gio::glib::Error> {
    let trash = gio::File::for_uri("trash:///");
    let listing = trash.enumerate_children(ATTRS, FLAGS, gio::Cancellable::NONE)?;
    let mut records = Vec::new();
    while let Some(info) = listing.next_file(gio::Cancellable::NONE)? {
        let Some(path) = info.attribute_byte_string("trash::orig-path") else {
            continue;
        };
        let Some((id, parent_id)) = wanted.get(path.as_str()) else {
            continue;
        };
        if info.attribute_string("id::file").as_deref() != Some(id.as_str()) {
            continue;
        }
        let Some(date) = info.attribute_string("trash::deletion-date") else {
            continue;
        };
        records.push(Record {
            original: path.to_string(),
            id: id.clone(),
            parent_id: parent_id.clone(),
            uri: listing.child(&info).uri().to_string(),
            date: date.to_string(),
        });
    }
    Ok(records)
}

pub(crate) fn run(paths: Vec<String>, history: &mut Vec<Vec<Record>>) -> Result<Outcome, String> {
    let mut outcome = Outcome::default();
    if paths.is_empty() {
        let batch = history.last_mut().ok_or("No Trash action to undo")?;
        let wanted = batch
            .iter()
            .map(|r| (r.original.clone(), (r.id.clone(), r.parent_id.clone())))
            .collect();
        let current: HashSet<_> = inventory(&wanted)
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        batch.retain(|record| {
            let path = Path::new(&record.original);
            let restore = || -> Result<(), String> {
                if !current.contains(record) {
                    return Err("Trash item changed or no longer available".into());
                }
                if file_id(path.parent().unwrap())? != record.parent_id {
                    return Err("Original folder changed".into());
                }
                if path.try_exists().map_err(|e| e.to_string())? || path.is_symlink() {
                    return Err("Original name is occupied. Item remains in Trash.".into());
                }
                gio::File::for_uri(&record.uri)
                    .move_(
                        &gio::File::for_path(path),
                        gio::FileCopyFlags::NOFOLLOW_SYMLINKS
                            | gio::FileCopyFlags::NO_FALLBACK_FOR_MOVE,
                        gio::Cancellable::NONE,
                        None,
                    )
                    .map_err(|e| e.to_string())
            };
            match restore() {
                Ok(()) => {
                    outcome.completed.push(record.original.clone());
                    false
                }
                Err(error) => {
                    outcome.errors.push(format!("{}: {error}", record.original));
                    true
                }
            }
        });
        if batch.is_empty() {
            history.pop();
        }
    } else {
        let mut wanted = HashMap::new();
        for original in &paths {
            let path = Path::new(original);
            let parent = path.parent().ok_or("Cannot trash the filesystem root")?;
            if super::copy_worker::is_active_workspace(path) || path.file_name().is_none() {
                return Err("Invalid Trash selection".into());
            }
            wanted.insert(original.clone(), (file_id(path)?, file_id(parent)?));
        }
        let prior: HashSet<_> = inventory(&wanted)
            .map_err(|e| format!("Trash unavailable: {e}"))?
            .into_iter()
            .map(|r| r.uri)
            .collect();
        for original in paths {
            let path = Path::new(&original);
            if file_id(path).as_ref() != Ok(&wanted[&original].0) {
                outcome.errors.push(format!("{original}: entry changed"));
                continue;
            }
            match gio::File::for_path(path).trash(gio::Cancellable::NONE) {
                Ok(()) => outcome.completed.push(original),
                Err(e) => outcome.errors.push(format!("{original}: {e}")),
            }
        }
        let completed: HashSet<_> = outcome.completed.iter().collect();
        let mut records = inventory(&wanted).unwrap_or_default();
        records.retain(|r| completed.contains(&r.original) && !prior.contains(&r.uri));
        let mut counts = HashMap::new();
        for record in &records {
            *counts.entry(record.original.clone()).or_insert(0) += 1;
        }
        records.retain(|record| counts[&record.original] == 1);
        if records.len() != completed.len() {
            outcome.errors.push(
                "Some items could not be matched for Undo. Restore them from system Trash.".into(),
            );
        }
        if !records.is_empty() {
            history.push(records);
        }
    }
    outcome.can_undo = !history.is_empty();
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a private D-Bus session and temporary home"]
    fn system_trash_undo_respects_collisions_and_retries() {
        let root = tempfile::tempdir_in(std::env::var_os("HOME").unwrap()).unwrap();
        let path = root.path().join("name #1");
        let name = path.to_str().unwrap().to_owned();
        let mut history = Vec::new();
        std::fs::write(&path, "original").unwrap();
        let folder = root.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("child"), "nested").unwrap();
        let moved = run(
            vec![name.clone(), folder.to_string_lossy().into_owned()],
            &mut history,
        )
        .unwrap();
        assert!(moved.errors.is_empty(), "{:?}", moved.errors);
        assert!(moved.can_undo && !path.exists());
        std::fs::write(&path, "new").unwrap();
        let blocked = run(vec![], &mut history).unwrap();
        assert!(blocked.can_undo && blocked.completed.len() == 1);
        assert_eq!(std::fs::read(folder.join("child")).unwrap(), b"nested");
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        std::fs::rename(&path, root.path().join("other")).unwrap();
        let restored = run(vec![], &mut history).unwrap();
        assert!(restored.errors.is_empty(), "{:?}", restored.errors);
        assert_eq!(restored.completed, [name]);
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        assert!(!restored.can_undo);
    }
}
