use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io};

/**
 * Represents a failure that occurred during the copy operation.
 */
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyFailure {
    pub source: String,
    pub message: String,
}

/**
 * Represents a conflict that occurred during the copy operation.
 */
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyConflict {
    pub source: String,
    pub destination: String,
    pub expected: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<Vec<MergeFile>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rename: Option<String>,
    #[serde(default)]
    pub incompatible: bool,
}

/**
 * Represents the result of a copy operation.
 */
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub completed: Vec<String>,
    pub moved_sources: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deferred_sources: Vec<String>,
    pub review_sources: Vec<String>,
    pub conflicts: Vec<CopyConflict>,
    pub failures: Vec<CopyFailure>,
    pub cancelled: bool,
    pub recovery: Vec<String>,
    #[serde(skip)]
    pub changed_destinations: Vec<PathBuf>,
}

// Resolve known conflicts before starting a multi-item move. The renderer
// resubmits untouched items alongside the approved replacements as one batch.
impl CopyResult {
    pub(crate) fn defer_move_conflicts(
        &mut self,
        sources: &[String],
        destination: &std::path::Path,
        cancelled: &std::sync::atomic::AtomicBool,
        mut version: impl FnMut(&Path) -> io::Result<Option<String>>,
        entry_version: fn(&Path) -> io::Result<String>,
    ) -> bool {
        if sources.len() < 2 {
            return false;
        }
        let mut deferred = Vec::new();
        for source in sources {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                self.cancelled = true;
                return true;
            }
            let Some(name) = std::path::Path::new(source).file_name() else {
                continue;
            };
            let target = destination.join(name);
            match version(&target).and_then(|token| {
                token
                    .map(|expected| {
                        CopyConflict::inspect(source, &target, expected, cancelled, entry_version)
                    })
                    .transpose()
            }) {
                Ok(Some(conflict)) => self.conflicts.push(conflict),
                Ok(None) => deferred.push(source.clone()),
                Err(error) => {
                    self.cancelled = cancelled.load(std::sync::atomic::Ordering::Acquire);
                    self.conflicts.clear();
                    self.failures.push(CopyFailure {
                        source: source.clone(),
                        message: error.to_string(),
                    });
                    return true;
                }
            }
        }
        if self.conflicts.is_empty() {
            return false;
        }
        self.deferred_sources = deferred;
        true
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeFile {
    pub source: String,
    pub destination: String,
    pub expected: String,
    pub replace: bool,
    pub incompatible: bool,
}

pub type MergeChoices = std::collections::HashMap<PathBuf, (String, bool)>;

impl CopyConflict {
    // Only offer a merge for real directories. Never follow a link into another tree.
    pub fn inspect(
        source: &str,
        destination: &Path,
        expected: String,
        cancelled: &AtomicBool,
        version: fn(&Path) -> io::Result<String>,
    ) -> io::Result<Self> {
        let mut merge = None;
        let folder = real_folder(Path::new(source))?;
        let existing_folder = real_folder(destination)?;
        if expected.starts_with("tree:") && folder && existing_folder {
            let mut files = Vec::new();
            inspect_children(
                Path::new(source),
                destination,
                cancelled,
                version,
                &mut files,
                0,
                &mut 100_000,
            )?;
            merge = Some(files);
        }
        Ok(Self {
            source: source.to_owned(),
            destination: destination.to_string_lossy().into_owned(),
            expected,
            merge,
            rename: None,
            incompatible: folder != existing_folder,
        })
    }

    pub fn target(&self, original: &Path) -> io::Result<PathBuf> {
        let Some(name) = &self.rename else {
            return Ok(original.to_owned());
        };
        crate::validate_entry_name(name).map_err(io::Error::other)?;
        let target = original.with_file_name(name);
        match fs::symlink_metadata(&target) {
            Ok(_) => Err(io::Error::other(
                "The new name is already in use. Choose another name.",
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(target),
            Err(error) => Err(error),
        }
    }

    pub fn merge_choices(&self) -> io::Result<MergeChoices> {
        let files = self
            .merge
            .as_ref()
            .ok_or_else(|| io::Error::other("Folder merge requires confirmation"))?;
        let mut choices = MergeChoices::new();
        for item in files {
            let relative = Path::new(&item.destination)
                .strip_prefix(&self.destination)
                .map_err(io::Error::other)?;
            if relative.as_os_str().is_empty()
                || !relative
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                || Path::new(&self.source).join(relative) != Path::new(&item.source)
                || choices
                    .insert(
                        relative.to_owned(),
                        (item.expected.clone(), item.replace && !item.incompatible),
                    )
                    .is_some()
            {
                return Err(io::Error::other("Invalid folder merge choice"));
            }
        }
        Ok(choices)
    }
}

fn real_folder(path: &Path) -> io::Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(io::Error::other("Cannot merge through a reparse point"));
        }
    }
    Ok(metadata.is_dir())
}

fn inspect_children(
    source: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
    version: fn(&Path) -> io::Result<String>,
    files: &mut Vec<MergeFile>,
    depth: usize,
    remaining: &mut usize,
) -> io::Result<()> {
    if depth >= 128 {
        return Err(io::Error::other("Folder merge exceeds depth limit"));
    }
    for entry in fs::read_dir(source)? {
        if cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| io::Error::other("Folder merge exceeds entry limit"))?;
        let entry = entry?;
        let target = destination.join(entry.file_name());
        let target_dir = match real_folder(&target) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            value => value?,
        };
        let path = entry.path();
        let source_dir = real_folder(&path)?;
        if source_dir && target_dir {
            inspect_children(
                &path,
                &target,
                cancelled,
                version,
                files,
                depth + 1,
                remaining,
            )?;
        } else {
            let name = |p: &Path| {
                p.to_str()
                    .map(str::to_owned)
                    .ok_or_else(|| io::Error::other("Unsupported merge filename"))
            };
            files.push(MergeFile {
                source: name(&path)?,
                destination: name(&target)?,
                expected: version(&target)?,
                replace: false,
                incompatible: source_dir != target_dir,
            });
        }
    }
    Ok(())
}
