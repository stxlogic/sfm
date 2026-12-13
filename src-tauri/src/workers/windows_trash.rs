use crate::common::windows_shell::{fixed_drive, wide, Apartment};
use crate::delete_worker::{identity, Identity};
use crate::windows_paths::{hold_directory, open_entry, validate_filesystem_path};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use windows::core::PCWSTR;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, KF_FLAG_DEFAULT,
    SIGDN_DESKTOPABSOLUTEPARSING, TSF_NORMAL,
};
use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

pub(crate) struct Record {
    original: String,
    parent: Identity,
    recycled: Vec<u16>,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    completed: Vec<String>,
    errors: Vec<String>,
    can_undo: bool,
}

type Error = Box<dyn std::error::Error>;

fn item(path: &[u16]) -> windows::core::Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }
}

fn recycle(path: &Path, bin: &IShellItem) -> Result<(Identity, IShellItem), Error> {
    validate_filesystem_path(path)?;
    if !fixed_drive(path) || path.file_name().is_none() {
        return Err("Recycle Bin requires a local file or folder".into());
    }
    let parents = hold_directory(path.parent().unwrap(), &AtomicBool::new(false))?;
    let parent = identity(parents.last().unwrap())?;
    let file = open_entry(path, FILE_READ_ATTRIBUTES)?;
    identity(&file)?; // Reject junctions and other reparse points.
    let entry = item(&wide(path))?;
    unsafe {
        let source: ITransferSource = entry.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        drop(file);
        // RecycleItem has no permanent-delete fallback.
        Ok((
            parent,
            source.RecycleItem(&entry, bin, TSF_NORMAL.0 as u32)?,
        ))
    }
}

fn restore(record: &Record) -> Result<(), Error> {
    let path = Path::new(&record.original);
    let parent = path.parent().unwrap();
    let parents = hold_directory(parent, &AtomicBool::new(false))?;
    if identity(parents.last().unwrap())? != record.parent {
        return Err("Original folder changed".into());
    }
    match path.symlink_metadata() {
        Ok(_) => return Err("Original name is occupied. Item remains in the Recycle Bin.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let recycled = item(&record.recycled)?;
    let folder = item(&wide(parent))?;
    let name = wide(Path::new(path.file_name().unwrap()));
    unsafe {
        let source: ITransferSource = recycled.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        // Do not authorize replacement, renaming or folder merging.
        source.MoveItem(
            &recycled,
            &folder,
            PCWSTR(name.as_ptr()),
            TSF_NORMAL.0 as u32,
        )?;
    }
    Ok(())
}

pub(crate) fn run(paths: Vec<String>, history: &mut Vec<Vec<Record>>) -> Result<Outcome, String> {
    let _apartment = Apartment::enter().map_err(|e| e.to_string())?;
    let mut outcome = Outcome::default();
    if paths.is_empty() {
        let batch = history.last_mut().ok_or("No Recycle Bin action to undo")?;
        batch.retain(|record| match restore(record) {
            Ok(()) => {
                outcome.completed.push(record.original.clone());
                false
            }
            Err(e) => {
                outcome.errors.push(format!("{}: {e}", record.original));
                true
            }
        });
        if batch.is_empty() {
            history.pop();
        }
    } else {
        let bin: IShellItem =
            unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }
                .map_err(|e| e.to_string())?;
        let mut batch = Vec::new();
        for original in paths {
            match recycle(Path::new(&original), &bin) {
                Err(e) => outcome.errors.push(format!("{original}: {e}")),
                Ok((parent, entry)) => {
                    outcome.completed.push(original.clone());
                    // Store a Shell identifier, never an apartment-bound COM pointer.
                    match unsafe { entry.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) } {
                        Ok(id) => {
                            let recycled =
                                unsafe { id.as_wide() }.iter().copied().chain([0]).collect();
                            unsafe { CoTaskMemFree(Some(id.0.cast())) };
                            batch.push(Record {
                                original,
                                parent,
                                recycled,
                            });
                        }
                        Err(_) => outcome
                            .errors
                            .push(format!("Restore {original} from the Recycle Bin.")),
                    }
                }
            }
        }
        if !batch.is_empty() {
            history.push(batch);
        }
    }
    outcome.can_undo = !history.is_empty();
    Ok(outcome)
}
