use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct OperationQueue {
    active: Arc<Mutex<Vec<Arc<Reservation>>>>,
}

pub struct OperationPermit {
    active: Arc<Mutex<Vec<Arc<Reservation>>>>,
    reservation: Arc<Reservation>,
}

enum Reservation {
    Exclusive,
    #[cfg(target_os = "linux")]
    Paths(Box<PathReservation>),
}

#[cfg(target_os = "linux")]
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[cfg(target_os = "linux")]
type FileIdentity = (u64, u64);

#[cfg(target_os = "linux")]
pub struct PathAccess {
    path: PathBuf,
    requested: PathBuf,
    identity: Option<FileIdentity>,
    requested_identity: Option<FileIdentity>,
    ancestors: Vec<FileIdentity>,
    write: bool,
    transfer_directory: bool,
}

#[cfg(target_os = "linux")]
impl PathAccess {
    pub fn entry(path: &Path, write: bool) -> std::io::Result<Self> {
        let name = path
            .file_name()
            .ok_or_else(|| std::io::Error::other("Expected a file or folder entry"))?;
        let parent = path.parent().unwrap().canonicalize()?;
        Self::new(parent.join(name), path, write)
    }

    #[cfg(test)]
    pub fn directory(path: &Path) -> std::io::Result<Self> {
        Self::new(path.canonicalize()?, path, true)
    }

    pub fn transfer_directory(path: &Path) -> std::io::Result<Self> {
        let mut access = Self::new(path.canonicalize()?, path, false)?;
        access.transfer_directory = true;
        Ok(access)
    }

    fn new(path: PathBuf, requested: &Path, write: bool) -> std::io::Result<Self> {
        use std::os::unix::fs::MetadataExt;

        fn identity(path: &Path) -> std::io::Result<Option<FileIdentity>> {
            match std::fs::symlink_metadata(path) {
                Ok(stat) => Ok(Some((stat.dev(), stat.ino()))),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }

        let ancestors = path
            .ancestors()
            .skip(1)
            .chain(
                (requested != path)
                    .then_some(requested)
                    .into_iter()
                    .flat_map(|alias| alias.ancestors().skip(1)),
            )
            .map(identity)
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        Ok(Self {
            identity: identity(&path)?,
            requested_identity: if requested != path {
                identity(requested)?
            } else {
                None
            },
            path,
            requested: requested.to_owned(),
            ancestors,
            write,
            transfer_directory: false,
        })
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct AccessIndex {
    direct_paths: HashSet<PathBuf>,
    ancestor_paths: HashSet<PathBuf>,
    direct_ids: HashSet<FileIdentity>,
    ancestor_ids: HashSet<FileIdentity>,
}

#[cfg(target_os = "linux")]
impl AccessIndex {
    fn shares_entry(&self, other: &Self) -> bool {
        !self.direct_paths.is_disjoint(&other.direct_paths)
            || !self.direct_ids.is_disjoint(&other.direct_ids)
    }

    fn contains_entry_under(&self, parents: &Self) -> bool {
        self.shares_entry(parents)
            || !self.ancestor_paths.is_disjoint(&parents.direct_paths)
            || !self.ancestor_ids.is_disjoint(&parents.direct_ids)
    }

    fn insert(&mut self, access: &PathAccess) {
        for path in [&access.path, &access.requested] {
            self.direct_paths.insert(path.clone());
            self.ancestor_paths
                .extend(path.ancestors().skip(1).map(Path::to_owned));
        }
        self.direct_ids.extend(access.identity);
        self.direct_ids.extend(access.requested_identity);
        self.ancestor_ids.extend(access.ancestors.iter().copied());
    }

    fn overlaps(&self, other: &Self) -> bool {
        !self.direct_paths.is_disjoint(&other.direct_paths)
            || !self.direct_paths.is_disjoint(&other.ancestor_paths)
            || !self.ancestor_paths.is_disjoint(&other.direct_paths)
            || !self.direct_ids.is_disjoint(&other.direct_ids)
            || !self.direct_ids.is_disjoint(&other.ancestor_ids)
            || !self.ancestor_ids.is_disjoint(&other.direct_ids)
    }
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct PathReservation {
    reads: AccessIndex,
    writes: AccessIndex,
    transfer_dirs: AccessIndex,
    staging_parents: AccessIndex,
}

impl OperationQueue {
    pub fn try_start(&self) -> Result<OperationPermit, String> {
        self.reserve(Reservation::Exclusive)
    }

    #[cfg(target_os = "linux")]
    pub fn try_start_paths(&self, paths: Vec<PathAccess>) -> Result<OperationPermit, String> {
        let mut reservation = PathReservation::default();
        for path in &paths {
            if path.transfer_directory {
                reservation.transfer_dirs.insert(path);
            } else if path.write {
                reservation.writes.insert(path);
                if let Some(parent) = path.path.ancestors().find_map(|entry| {
                    entry
                        .file_name()
                        .is_some_and(|name| name.as_encoded_bytes().starts_with(b".efm-copy-"))
                        .then(|| entry.parent())
                        .flatten()
                }) {
                    let parent = PathAccess::transfer_directory(parent)
                        .map_err(|error| error.to_string())?;
                    reservation.staging_parents.insert(&parent);
                }
            } else {
                reservation.reads.insert(path);
            }
        }
        self.reserve(Reservation::Paths(Box::new(reservation)))
    }

    pub fn try_start_rename(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> Result<OperationPermit, String> {
        #[cfg(target_os = "linux")]
        {
            let source = PathAccess::entry(source, true).map_err(|error| error.to_string())?;
            let destination =
                PathAccess::entry(destination, true).map_err(|error| error.to_string())?;
            self.try_start_paths(vec![source, destination])
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (source, destination);
            self.try_start()
        }
    }

    fn reserve(&self, reservation: Reservation) -> Result<OperationPermit, String> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active.len() >= 4 {
            return Err("Four file operations are already running".to_owned());
        }
        if active
            .iter()
            .any(|other| match (&reservation, other.as_ref()) {
                #[cfg(target_os = "linux")]
                (Reservation::Paths(paths), Reservation::Paths(other)) => {
                    paths.writes.overlaps(&other.writes)
                        || paths.writes.overlaps(&other.reads)
                        || paths.reads.overlaps(&other.writes)
                        || paths.transfer_dirs.shares_entry(&other.transfer_dirs)
                        || paths.transfer_dirs.shares_entry(&other.staging_parents)
                        || other.transfer_dirs.shares_entry(&paths.staging_parents)
                        || paths.transfer_dirs.contains_entry_under(&other.writes)
                        || other.transfer_dirs.contains_entry_under(&paths.writes)
                }
                _ => true,
            })
        {
            return Err("A file operation already uses an overlapping path".to_owned());
        }
        let reservation = Arc::new(reservation);
        active.push(Arc::clone(&reservation));
        Ok(OperationPermit {
            active: Arc::clone(&self.active),
            reservation,
        })
    }
}

impl Drop for OperationPermit {
    fn drop(&mut self) {
        self.active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .retain(|entry| !Arc::ptr_eq(entry, &self.reservation));
    }
}

#[cfg(test)]
mod tests {
    use super::OperationQueue;

    #[test]
    fn exclusive_mutation_waits_for_its_permit_to_be_dropped() {
        let queue = OperationQueue::default();
        let first = queue.try_start().unwrap();
        assert!(queue.try_start().is_err());
        drop(first);
        assert!(queue.try_start().is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn disjoint_operations_and_shared_reads_run_while_aliases_conflict() {
        use super::PathAccess;
        use std::fs;
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("efm-reservation-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for name in ["source", "first", "second"] {
            fs::create_dir(root.join(name)).unwrap();
            fs::write(root.join(name).join("file"), name).unwrap();
        }
        symlink(root.join("first"), root.join("alias")).unwrap();
        fs::hard_link(root.join("source/file"), root.join("linked-file")).unwrap();
        let queue = OperationQueue::default();
        let reserve_copy = |destination| {
            queue.try_start_paths(vec![
                PathAccess::entry(&root.join("source/file"), false).unwrap(),
                PathAccess::directory(&root.join(destination)).unwrap(),
            ])
        };
        let first = reserve_copy("first").unwrap();
        let second = reserve_copy("second").unwrap();
        assert!(reserve_copy("alias").is_err());
        for path in ["first/file", "alias/file", "linked-file"] {
            assert!(queue
                .try_start_paths(vec![PathAccess::entry(&root.join(path), true).unwrap()])
                .is_err());
        }
        drop(first);
        let through_alias = reserve_copy("alias").unwrap();
        assert!(queue
            .try_start_paths(vec![PathAccess::entry(&root.join("alias"), true).unwrap()])
            .is_err());
        drop(through_alias);
        assert!(queue
            .try_start_paths(vec![
                PathAccess::entry(&root.join("alias/file"), true).unwrap()
            ])
            .is_ok());
        assert!(queue
            .try_start_paths(vec![
                PathAccess::entry(&root.join("linked-file"), true).unwrap()
            ])
            .is_err());
        drop(second);
        assert!(queue
            .try_start_paths(vec![
                PathAccess::entry(&root.join("linked-file"), true).unwrap()
            ])
            .is_ok());
        fs::remove_dir_all(root).unwrap();
    }
}
