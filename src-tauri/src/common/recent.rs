use super::libfs::{get_file, DeferredEntry, FileEntry, ListingFailure, ProgressiveListing};
use quick_xml::{events::Event, Reader};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read},
    path::PathBuf,
};
use tauri::Url;

pub fn paths() -> Result<Vec<PathBuf>, String> {
    let file = dirs::data_dir()
        .ok_or("Desktop data directory unavailable")?
        .join("recently-used.xbel");
    let mut input = String::new();
    match File::open(file) {
        Ok(file) => {
            file.take(8 * 1024 * 1024 + 1)
                .read_to_string(&mut input)
                .map_err(|error| error.to_string())?;
            if input.len() > 8 * 1024 * 1024 {
                return Err("Recent file history is too large".into());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.to_string()),
    }
    parse(&input)
}

fn parse(input: &str) -> Result<Vec<PathBuf>, String> {
    let mut reader = Reader::from_str(input);
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut depth = 0usize;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("Invalid Recent history: {error}"))?;
        let starting = matches!(event, Event::Start(_));
        match event {
            Event::Start(tag) | Event::Empty(tag) => {
                if depth == 1 && tag.name().as_ref() == "bookmark" {
                    for attribute in tag.attributes() {
                        let attribute = attribute.map_err(|error| error.to_string())?;
                        if attribute.key.as_ref() != "href" {
                            continue;
                        }
                        let uri = attribute
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .map_err(|error| error.to_string())?;
                        if let Ok(url) = Url::parse(&uri) {
                            if url.query().is_none() && url.fragment().is_none() {
                                if let Ok(path) = url.to_file_path() {
                                    if seen.insert(path.clone()) {
                                        entries.push(path);
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
                if starting {
                    depth += 1;
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or("Invalid Recent history")?,
            Event::DocType(_) => return Err("Recent history cannot contain a document type".into()),
            Event::Eof if depth == 0 => break,
            Event::Eof => return Err("Incomplete Recent history".into()),
            _ => {}
        }
    }
    Ok(entries)
}

impl ProgressiveListing {
    pub fn read_recent(paths: Vec<PathBuf>, workspace: Vec<String>, listing: Self) -> Self {
        let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        listing.read_paths(paths, workspace, &mountinfo)
    }

    fn read_paths(mut self, paths: Vec<PathBuf>, workspace: Vec<String>, mountinfo: &str) -> Self {
        let mounts = mount_points(mountinfo);
        let workspace: HashSet<PathBuf> = workspace.into_iter().map(PathBuf::from).collect();
        let mut seen = HashSet::new();
        for path in paths.into_iter().chain(workspace.iter().cloned()) {
            if !seen.insert(path.clone()) {
                continue;
            }
            if mounts
                .iter()
                .find(|(mount, _)| path.starts_with(mount))
                .is_some_and(|(_, slow)| *slow)
            {
                if let Ok(uri) = Url::from_file_path(&path) {
                    self.deferred.push(DeferredEntry {
                        uri: uri.into(),
                        path: path.to_string_lossy().into_owned(),
                    });
                }
            } else {
                match get_file(&path) {
                    Ok(entry) => self.entries.push(entry),
                    Err(error)
                        if workspace.contains(&path) && error.kind() != io::ErrorKind::NotFound =>
                    {
                        self.failures.push(ListingFailure {
                            path: path.to_string_lossy().into_owned(),
                            message: error.to_string(),
                        });
                    }
                    Err(_) => {}
                }
            }
        }
        self
    }
}

fn mount_points(input: &str) -> Vec<(PathBuf, bool)> {
    use std::os::unix::ffi::OsStringExt;

    let mut mounts: Vec<_> = input
        .lines()
        .filter_map(|line| {
            let (mount, filesystem) = line.split_once(" - ")?;
            let filesystem = filesystem.split_whitespace().next()?;
            let mount = mount.split_whitespace().nth(4)?;
            let mut decoded = Vec::new();
            let mut bytes = mount.as_bytes().iter().copied();
            while let Some(byte) = bytes.next() {
                if byte == b'\\' {
                    let digits = [bytes.next()?, bytes.next()?, bytes.next()?];
                    let value = u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 8).ok()?;
                    decoded.push(value);
                } else {
                    decoded.push(byte);
                }
            }
            let slow = matches!(
                filesystem,
                "cifs" | "smb3" | "nfs" | "nfs4" | "autofs" | "9p" | "ceph" | "afs" | "fuse"
            ) || filesystem.starts_with("fuse.");
            Some((PathBuf::from(std::ffi::OsString::from_vec(decoded)), slow))
        })
        .collect();
    mounts.sort_by_key(|(path, _)| std::cmp::Reverse(path.as_os_str().len()));
    mounts
}

pub fn deferred_entry(uri: &str) -> Result<Option<FileEntry>, String> {
    let path = Url::parse(uri)
        .ok()
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .and_then(|url| url.to_file_path().ok())
        .ok_or("Expected a local file URL")?;
    if !path.is_absolute() || uri.len() > 65_536 || path.as_os_str().as_encoded_bytes().contains(&0)
    {
        return Err("Expected a local file URL".into());
    }
    Ok(get_file(&path).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defers_network_paths_but_checks_nested_local_mounts_now() {
        let mounts = r"1 0 0:1 / / rw - ext4 /dev/root rw
2 1 0:2 / /mnt/network\040share rw - cifs //host/share rw
3 2 0:3 / /mnt/network\040share/local rw - ext4 /dev/local rw";
        let root = "/mnt/network share";
        let listing = ProgressiveListing::default().read_paths(
            vec![
                PathBuf::from(format!("{root}/pending")),
                PathBuf::from(format!("{root}/local/missing")),
            ],
            vec![format!("{root}/pending")],
            mounts,
        );
        assert!(listing.entries.is_empty());
        assert_eq!(listing.deferred.len(), 1);
        assert_eq!(
            listing.deferred[0].uri,
            "file:///mnt/network%20share/pending"
        );
    }

    #[test]
    fn resolves_encoded_local_bookmarks_once_and_skips_stale_entries() {
        let folder = std::env::temp_dir().join(format!(
            "sfm-recent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("a & b.txt");
        std::fs::write(&file, "example").unwrap();
        let url = Url::from_file_path(&file)
            .unwrap()
            .to_string()
            .replace('&', "&amp;");
        let missing = Url::from_file_path(folder.join("missing.txt")).unwrap();
        let xml = format!(
            r#"<xbel><bookmark href="{url}"/><bookmark href="{url}"/>
            <bookmark href="{missing}"/><bookmark href="https://example.com/a"/></xbel>"#
        );
        let entries = ProgressiveListing::read_recent(
            parse(&xml).unwrap(),
            vec![],
            ProgressiveListing::default(),
        )
        .entries;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "a & b.txt");
        assert!(parse("<xbel><bookmark>").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
