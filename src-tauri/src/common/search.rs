use super::libfs::{get_file, FileEntry};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, ReadDir},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};

const MAX_SCAN: usize = 100_000;
const MAX_RESULTS: usize = 5_000;
const MAX_DEPTH: usize = 64;

#[derive(Default)]
pub struct Searches {
    next_id: AtomicU64,
    active: Mutex<HashMap<u64, Arc<Search>>>,
}

struct Search {
    cancelled: AtomicBool,
    cursor: Mutex<Cursor>,
}

struct Cursor {
    dirs: Vec<ReadDir>,
    query: String,
    show_hidden: bool,
    options: SearchOptions,
    scanned: usize,
    matches: usize,
    skipped: usize,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    min_size: Option<u64>,
    max_size: Option<u64>,
    modified_from: Option<i64>,
    modified_to: Option<i64>,
    folder_depth: Option<usize>,
}

impl SearchOptions {
    fn validate(&self) -> Result<(), String> {
        if self
            .min_size
            .zip(self.max_size)
            .is_some_and(|(min, max)| min > max)
        {
            return Err("Minimum size cannot be greater than maximum size".into());
        }
        if self
            .modified_from
            .zip(self.modified_to)
            .is_some_and(|(from, to)| from > to)
        {
            return Err("Modified from cannot be later than modified to".into());
        }
        if self
            .folder_depth
            .is_some_and(|depth| !(1..=5).contains(&depth))
        {
            return Err("Maximum search depth must be between 1 and 5".into());
        }
        Ok(())
    }

    fn matches(&self, entry: &FileEntry) -> bool {
        self.min_size.is_none_or(|min| entry.size >= min)
            && self.max_size.is_none_or(|max| entry.size <= max)
            && self.modified_from.is_none_or(|from| entry.mtime >= from)
            && self.modified_to.is_none_or(|to| entry.mtime <= to)
    }
}

#[derive(Serialize)]
pub struct SearchPage {
    entries: Vec<FileEntry>,
    skipped: usize,
    done: bool,
    limited: bool,
}

impl Searches {
    pub fn start(
        &self,
        root: &Path,
        query: &str,
        show_hidden: bool,
        options: SearchOptions,
    ) -> Result<String, String> {
        let query = query.trim();
        if query.is_empty() || query.len() > 1024 {
            return Err("Enter a search term of at most 1,024 bytes".into());
        }
        options.validate()?;
        let directory = fs::read_dir(root).map_err(|error| error.to_string())?;
        let mut active = self.active.lock().unwrap();
        if active.len() >= 8 {
            return Err("At most eight searches can run at once".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        active.insert(
            id,
            Arc::new(Search {
                cancelled: AtomicBool::new(false),
                cursor: Mutex::new(Cursor {
                    dirs: vec![directory],
                    query: query.to_lowercase(),
                    show_hidden,
                    options,
                    scanned: 0,
                    matches: 0,
                    skipped: 0,
                }),
            }),
        );
        Ok(id.to_string())
    }

    pub fn next(&self, id: u64) -> Result<SearchPage, String> {
        let search = self
            .active
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .ok_or("Search has ended")?;
        let mut cursor = search
            .cursor
            .try_lock()
            .map_err(|_| "Search batch already in progress")?;
        let page = cursor.page(&search.cancelled);
        if page.done {
            self.cancel(id);
        }
        Ok(page)
    }

    pub fn cancel(&self, id: u64) {
        if let Some(search) = self.active.lock().unwrap().remove(&id) {
            search.cancelled.store(true, Ordering::Release);
        }
    }
}

impl Cursor {
    fn page(&mut self, cancelled: &AtomicBool) -> SearchPage {
        let mut entries = Vec::new();
        let mut limited = false;
        for _ in 0..512 {
            if cancelled.load(Ordering::Acquire) || entries.len() == 64 {
                break;
            }
            limited = self.scanned >= MAX_SCAN || self.matches >= MAX_RESULTS;
            if limited {
                break;
            }
            let Some(dir) = self.dirs.last_mut() else {
                break;
            };
            let Some(child) = dir.next() else {
                self.dirs.pop();
                continue;
            };
            self.scanned += 1;
            let Ok(child) = child else {
                self.skipped += 1;
                continue;
            };
            let name = child.file_name();
            let name = name.to_string_lossy();
            #[cfg(windows)]
            let hidden = name.starts_with('.') || {
                use std::os::windows::fs::MetadataExt;
                child
                    .metadata()
                    .is_ok_and(|metadata| metadata.file_attributes() & 2 != 0)
            };
            #[cfg(not(windows))]
            let hidden = name.starts_with('.');
            if !self.show_hidden && hidden {
                continue;
            }
            let Ok(kind) = child.file_type() else {
                self.skipped += 1;
                continue;
            };
            let path = child.path();
            if kind.is_dir()
                && !kind.is_symlink()
                && self
                    .options
                    .folder_depth
                    .is_none_or(|depth| self.dirs.len() <= depth)
            {
                if self.dirs.len() < MAX_DEPTH {
                    match fs::read_dir(&path) {
                        Ok(dir) => self.dirs.push(dir),
                        Err(_) => self.skipped += 1,
                    }
                } else {
                    self.skipped += 1;
                }
            }
            if name.to_lowercase().contains(&self.query) {
                match get_file(&path) {
                    Ok(entry) if self.options.matches(&entry) => {
                        entries.push(entry);
                        self.matches += 1;
                    }
                    Ok(_) => {}
                    Err(_) => self.skipped += 1,
                }
            }
        }
        SearchPage {
            entries,
            skipped: self.skipped,
            limited,
            done: limited || self.dirs.is_empty() || cancelled.load(Ordering::Acquire),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_search_batches_results_and_skips_hidden_directories() {
        let root = std::env::temp_dir().join(format!(
            "sfm-search-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("nested/.hidden")).unwrap();
        for index in 0..70 {
            fs::write(root.join(format!("nested/REPORT {index}.txt")), b"test").unwrap();
        }
        fs::write(root.join("nested/.hidden/report.txt"), b"hidden").unwrap();
        fs::write(root.join("nested/other.txt"), b"other").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("nested"), root.join("alias")).unwrap();
        let searches = Searches::default();
        let id = searches
            .start(&root, "report", false, SearchOptions::default())
            .unwrap()
            .parse()
            .unwrap();
        let first = searches.next(id).unwrap();
        assert_eq!(first.entries.len(), 64);
        assert!(!first.done);
        let last = searches.next(id).unwrap();
        assert!(last.done);
        assert_eq!(first.entries.len() + last.entries.len(), 70);
        assert!(searches.next(id).is_err());

        let id = searches
            .start(&root, "report", true, SearchOptions::default())
            .unwrap()
            .parse()
            .unwrap();
        let _ = searches.next(id).unwrap();
        searches.cancel(id);
        assert!(searches.next(id).is_err());
        fs::create_dir_all(root.join("nested/deep")).unwrap();
        fs::write(root.join("nested/deep/report.txt"), b"test").unwrap();
        fs::write(root.join("report-size.txt"), b"longer").unwrap();
        let old = fs::File::create(root.join("report-old.txt")).unwrap();
        use std::io::Write;
        (&old).write_all(b"test").unwrap();
        old.set_modified(std::time::UNIX_EPOCH).unwrap();
        let options = SearchOptions {
            min_size: Some(4),
            max_size: Some(4),
            modified_from: Some(1),
            folder_depth: Some(1),
            ..Default::default()
        };
        let id = searches
            .start(&root, "report", false, options)
            .unwrap()
            .parse()
            .unwrap();
        let first = searches.next(id).unwrap();
        let last = searches.next(id).unwrap();
        assert!(last.done);
        assert_eq!(first.entries.len() + last.entries.len(), 70);
        assert!(first
            .entries
            .iter()
            .chain(&last.entries)
            .all(|entry| entry.name.starts_with("REPORT")));
        fs::remove_dir_all(root).unwrap();
    }
}
