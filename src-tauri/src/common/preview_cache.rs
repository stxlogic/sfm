//! Persistent cache for decoded PNGs. Slots bound disk usage without a directory
//! scan or shared eviction index. A slot collision is just a cache miss.
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

const PREFIX: &str = "data:image/png;base64,";
const MAX_ENTRY: usize = 128 * 1024;
const SLOTS: u16 = 1024;

pub(super) fn cached(
    directory: Option<&Path>,
    decoder: &str,
    source: &[u8],
    render: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let Some(dir) = directory else {
        return render();
    };
    // Hash the bytes already read for decoding, including when size and mtime
    // match a previous listing. Never persist original paths, SVG or errors.
    let key = Sha256::new()
        .chain_update(decoder)
        .chain_update(source)
        .finalize();
    let slot = u16::from_le_bytes([key[0], key[1]]) % SLOTS;
    let path = dir.join(format!("{slot:03x}.thumb"));
    if let Some(hit) = load(&path, &key) {
        return Some(hit);
    }
    let data = render()?;
    if data.starts_with(PREFIX) && data.len() <= MAX_ENTRY {
        // Cache failures (including a full disk) must not hide a valid thumbnail.
        let _ = store(dir, &path, &key, data.as_bytes());
    }
    Some(data)
}

fn load(path: &Path, key: &[u8]) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_ENTRY as u64 + 64 {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    if &header[..32] != key {
        return None;
    }
    let mut data = String::new();
    file.take(MAX_ENTRY as u64 + 1)
        .read_to_string(&mut data)
        .ok()?;
    (data.len() <= MAX_ENTRY
        && data.starts_with(PREFIX)
        && Sha256::digest(data.as_bytes())[..] == header[32..])
        .then_some(data)
}

fn store(dir: &Path, path: &Path, key: &[u8], data: &[u8]) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(key)?;
    tmp.write_all(&Sha256::digest(data))?;
    tmp.write_all(data)?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_hit_rechecks_content_and_recovers_from_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let root = Some(dir.path());
        let first = format!("{PREFIX}AAAA");
        let second = format!("{PREFIX}BBBB");
        assert_eq!(
            cached(root, "png", b"old", || Some(first.clone())),
            Some(first.clone())
        );
        assert_eq!(
            cached(root, "png", b"old", || panic!("decoded twice")),
            Some(first.clone())
        );
        let path = fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut damaged = fs::read(&path).unwrap();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, damaged).unwrap();
        assert_eq!(
            cached(root, "png", b"old", || Some(first.clone())),
            Some(first)
        );
        assert_eq!(
            cached(root, "png", b"new", || Some(second.clone())),
            Some(second)
        );
    }

    #[test]
    fn failures_and_oversize_entries_are_not_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let root = Some(dir.path());
        assert!(cached(root, "png", b"a", || None).is_none());
        let large = format!("{PREFIX}{}", "A".repeat(MAX_ENTRY));
        assert!(cached(root, "png", b"a", || Some(large)).is_some());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
