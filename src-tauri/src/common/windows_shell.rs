use super::libfs::{get_file, DeferredEntry, FileEntry, ProgressiveListing};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::File;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::AtomicBool;
use windows::core::{Interface, PCWSTR};
use windows::Win32::{
    Foundation::SIZE,
    Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    },
    Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT},
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
    },
    UI::Shell::{
        FOLDERID_Recent, IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName,
        SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT, SIIGBF_THUMBNAILONLY, SLGP_RAWPATH,
    },
};
use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

pub(crate) struct Apartment;

impl Apartment {
    pub(crate) fn enter() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub(crate) fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn drive_type(path: &Path) -> Option<u32> {
    if !path.is_absolute() {
        return None;
    }
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return None,
    };
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    Some(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) })
}

pub(crate) fn fixed_drive(path: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    drive_type(path) == Some(DRIVE_FIXED)
}

fn remote_target(path: &Path) -> bool {
    const DRIVE_REMOTE: u32 = 4;
    crate::windows_paths::validate_filesystem_path(path).is_ok()
        && (!crate::windows_paths::is_drive_path(path) || drive_type(path) == Some(DRIVE_REMOTE))
}

pub fn defer_remote(listing: &mut ProgressiveListing, path: &str) -> bool {
    if !remote_target(Path::new(path)) {
        return false;
    }
    if !listing
        .deferred
        .iter()
        .any(|item| item.path.eq_ignore_ascii_case(path))
    {
        listing.deferred.push(DeferredEntry {
            uri: path.to_owned(),
            path: path.to_owned(),
        });
    }
    true
}

pub fn deferred_entry(path: &str) -> Option<FileEntry> {
    let path = Path::new(path);
    if !remote_target(path) {
        return None;
    }
    let _held = hold_entry(path)?;
    get_file(path).ok()
}

fn hold_local_entry(path: &Path) -> Option<(Vec<File>, File)> {
    if !fixed_drive(path) {
        return None;
    }
    hold_entry(path)
}

fn hold_entry(path: &Path) -> Option<(Vec<File>, File)> {
    crate::validate_entry_name(path.file_name()?.to_str()?).ok()?;
    let parents =
        crate::windows_paths::hold_directory(path.parent()?, &AtomicBool::new(false)).ok()?;
    let file = crate::windows_paths::open_entry(path, FILE_READ_ATTRIBUTES).ok()?;
    if file.metadata().ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }
    Some((parents, file))
}

pub fn edit_permissions(owner: isize, path: &Path) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{SHObjectProperties, SHOP_FILEPATH};
    let _apartment = Apartment::enter().map_err(|e| e.to_string())?;
    crate::windows_paths::validate_filesystem_path(path).map_err(|e| e.to_string())?;
    let _held =
        hold_local_entry(path).ok_or("Select a local file or folder outside reparse points.")?;
    // Let Windows authorize and apply ACL edits. Never synthesize an ACL from access probes.
    let opened = unsafe {
        SHObjectProperties(
            Some(HWND(owner as *mut _)),
            SHOP_FILEPATH,
            PCWSTR(wide(path).as_ptr()),
            windows::core::w!("Security"),
        )
    };
    opened.ok().map_err(|e| e.to_string())
}

pub fn recent() -> Result<ProgressiveListing, String> {
    let _apartment = Apartment::enter().map_err(|error| error.to_string())?;
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None) }
        .map_err(|error| error.to_string())?;
    let path = unsafe {
        let path = PathBuf::from(OsString::from_wide(folder.as_wide()));
        CoTaskMemFree(Some(folder.0.cast()));
        path
    };
    read_recent(&path).map_err(|error| error.to_string())
}

fn read_recent(folder: &Path) -> std::io::Result<ProgressiveListing> {
    let mut listing = ProgressiveListing::default();
    let mut links: Vec<_> = match std::fs::read_dir(folder) {
        Ok(entries) => entries
            .take(2048)
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let path = entry.path();
                if !path.extension()?.eq_ignore_ascii_case("lnk") {
                    return None;
                }
                let metadata = entry.metadata().ok()?;
                (metadata.is_file()
                    && metadata.len() <= 1024 * 1024
                    && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
                    .then(|| (metadata.modified().ok(), path))
            })
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(listing),
        Err(error) => return Err(error),
    };
    links.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut seen = HashSet::new();
    for (_, link) in links.into_iter().take(100) {
        let Some(target) = shortcut_target(&link).ok().flatten() else {
            continue;
        };
        let Some(path) = target.to_str() else {
            continue;
        };
        if defer_remote(&mut listing, path) {
            continue;
        }
        let key = path.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        let Some(_held) = hold_local_entry(&target) else {
            continue;
        };
        if let Ok(entry) = get_file(&target) {
            seen.insert(key);
            listing.entries.push(entry);
        }
    }
    Ok(listing)
}

fn shortcut_target(path: &Path) -> windows::core::Result<Option<PathBuf>> {
    let filename = wide(path);
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let persist: IPersistFile = link.cast()?;
    let mut output = vec![0u16; 32768];
    unsafe {
        persist.Load(PCWSTR(filename.as_ptr()), STGM_READ)?;
        link.GetPath(&mut output, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    let end = output.iter().position(|unit| *unit == 0).unwrap_or(0);
    Ok((end > 0).then(|| PathBuf::from(OsString::from_wide(&output[..end]))))
}

pub fn thumbnail(path: &Path, max_bytes: u64) -> Option<String> {
    let (_parents, file) = hold_local_entry(path)?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > max_bytes {
        return None;
    }
    let _apartment = Apartment::enter().ok()?;
    let filename = wide(path);
    let item: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(filename.as_ptr()), None).ok()? };
    let bitmap = unsafe {
        item.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_THUMBNAILONLY)
            .ok()?
    };
    let result = encode_bitmap(bitmap);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    result
}

pub fn drag_files(owner: isize, paths: &[String]) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize, DROPEFFECT_COPY};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::Shell::SHDoDragDrop;

    struct Ole;
    impl Drop for Ole {
        fn drop(&mut self) {
            unsafe { OleUninitialize() };
        }
    }
    if unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } >= 0 {
        return Err("The drag button was released.".into());
    }
    unsafe { OleInitialize(None) }.map_err(|error| error.to_string())?;
    let _ole = Ole;
    let data = drag_data(paths).map_err(|error| error.to_string())?;
    if unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } >= 0 {
        return Err("The drag button was released.".into());
    }
    unsafe { SHDoDragDrop(Some(HWND(owner as _)), &data, None, DROPEFFECT_COPY) }
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn drag_data(paths: &[String]) -> windows::core::Result<windows::Win32::System::Com::IDataObject> {
    use windows::Win32::UI::Shell::{
        BHID_DataObject, Common::ITEMIDLIST, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
    };

    struct Item(*mut ITEMIDLIST);
    impl Drop for Item {
        fn drop(&mut self) {
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
    let items = paths
        .iter()
        .map(|path| {
            let path = wide(Path::new(path));
            let mut item = Item(std::ptr::null_mut());
            unsafe { SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut item.0, 0, None)? };
            Ok(item)
        })
        .collect::<windows::core::Result<Vec<_>>>()?;
    let addresses: Vec<_> = items
        .iter()
        .map(|item| item.0 as *const ITEMIDLIST)
        .collect();
    let group = unsafe { SHCreateShellItemArrayFromIDLists(&addresses)? };
    unsafe { group.BindToHandler(None, &BHID_DataObject) }
}

pub fn open_with(
    path: &str,
    app_id: Option<&str>,
) -> Result<Option<Vec<crate::AssociatedApp>>, String> {
    use windows::core::PWSTR;
    use windows::Win32::UI::Shell::{SHAssocEnumHandlers, ASSOC_FILTER_RECOMMENDED};

    fn take_string(value: PWSTR) -> Option<String> {
        if value.is_null() {
            return None;
        }
        let text = unsafe { value.to_string().ok() };
        unsafe { CoTaskMemFree(Some(value.0.cast())) };
        text.filter(|text| !text.is_empty())
    }

    if !std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .is_file()
    {
        return Ok(None);
    }
    let mut choices = Vec::new();
    let _apartment = Apartment::enter().map_err(|error| error.to_string())?;
    let extension = Path::new(path).extension().and_then(|name| name.to_str());
    if let Some(extension) = extension.filter(|extension| extension.len() <= 64) {
        let name: Vec<_> = format!(".{extension}").encode_utf16().chain([0]).collect();
        if let Ok(handlers) =
            unsafe { SHAssocEnumHandlers(PCWSTR(name.as_ptr()), ASSOC_FILTER_RECOMMENDED) }
        {
            let mut seen = HashSet::new();
            for _ in 0..100 {
                let mut next = [None];
                unsafe { handlers.Next(&mut next, None) }.map_err(|error| error.to_string())?;
                let Some(handler) = next[0].take() else { break };
                let Some(id) = (unsafe { handler.GetName().ok().and_then(take_string) }) else {
                    continue;
                };
                if crate::validate_application_id(&id).is_err() {
                    continue;
                }
                if app_id == Some(id.as_str()) {
                    let data = drag_data(&[path.to_owned()]).map_err(|error| error.to_string())?;
                    unsafe { handler.Invoke(&data) }.map_err(|error| error.to_string())?;
                    return Ok(Some(Vec::new()));
                }
                if seen.insert(id.clone()) {
                    if let Some(name) = unsafe { handler.GetUIName().ok().and_then(take_string) } {
                        choices.push(crate::AssociatedApp { id, name });
                    }
                }
            }
        }
    }
    if app_id.is_some() {
        return Err("That application is no longer associated with this file type".into());
    }
    Ok(Some(choices))
}

fn encode_bitmap(bitmap: HBITMAP) -> Option<String> {
    let mut details = BITMAP::default();
    let read = unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut details as *mut BITMAP).cast()),
        )
    };
    let (width, height) = (details.bmWidth, details.bmHeight);
    if read == 0 || !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return None;
    }
    let rows = unsafe {
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        rows
    };
    if rows != height {
        return None;
    }
    let rgb: Vec<u8> = bgra
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .collect();
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().ok()?.write_image_data(&rgb).ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(output)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_drag_object_advertises_explorer_file_paths() -> Result<(), Box<dyn std::error::Error>>
    {
        use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
        use windows::Win32::System::Ole::CF_HDROP;

        let _apartment = Apartment::enter()?;
        let fixture = tempfile::tempdir()?;
        let source = fixture.path().join("Report.txt");
        std::fs::write(&source, "report")?;
        let data = drag_data(&[source.to_string_lossy().into_owned()])?;
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        };
        unsafe { data.QueryGetData(&format).ok()? };
        Ok(())
    }

    #[test]
    fn recent_defers_unc_without_opening_the_target() {
        let mut listing = ProgressiveListing::default();
        let path = r"\\offline.invalid\share\Report.txt";
        assert!(defer_remote(&mut listing, path));
        assert!(defer_remote(&mut listing, &path.to_lowercase()));
        assert!(!defer_remote(&mut listing, r"\\offline.invalid\pipe\test"));
        assert!(!defer_remote(
            &mut listing,
            r"\\offline.invalid\share\..\test"
        ));
        assert!(!defer_remote(&mut listing, "relative"));
        assert_eq!(listing.deferred.len(), 1);
        assert_eq!(listing.deferred[0].uri, path);
        assert!(listing.entries.is_empty());
    }

    #[test]
    fn recent_returns_existing_targets_and_deduplicates_shortcuts(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _apartment = Apartment::enter()?;
        let fixture = tempfile::tempdir()?;
        let target = fixture.path().join("Report.txt");
        std::fs::write(&target, "report")?;
        let missing = fixture.path().join("Missing.txt");
        for (name, path) in [
            ("First.lnk", &target),
            ("Duplicate.lnk", &target),
            ("Missing.lnk", &missing),
        ] {
            let link: IShellLinkW =
                unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
            let destination = wide(&fixture.path().join(name));
            let target_path = wide(path);
            unsafe {
                link.SetPath(PCWSTR(target_path.as_ptr()))?;
                link.cast::<IPersistFile>()?
                    .Save(PCWSTR(destination.as_ptr()), true)?;
            }
        }
        std::fs::write(fixture.path().join("Broken.lnk"), "invalid")?;
        let listing = read_recent(fixture.path())?;
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(Path::new(&listing.entries[0].path), target);
        Ok(())
    }

    #[test]
    fn shell_decodes_a_bmp_and_rejects_corrupt_input() -> std::io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let source = fixture.path().join("Sample.bmp");
        // Four 24-bit red pixels per row. Rows are already aligned to four bytes.
        let mut bmp = vec![0u8; 54 + 48];
        bmp[..2].copy_from_slice(b"BM");
        let length = bmp.len() as u32;
        bmp[2..6].copy_from_slice(&length.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&4i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&4i32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        for pixel in bmp[54..].chunks_exact_mut(3) {
            pixel[2] = 255;
        }
        std::fs::write(&source, bmp)?;
        let png =
            super::super::image_preview::read_preview(&source).expect("Windows BMP thumbnail");
        let bytes = STANDARD
            .decode(png.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (4, 4));
        std::fs::write(fixture.path().join("Broken.bmp"), b"invalid")?;
        assert!(
            super::super::image_preview::read_preview(&fixture.path().join("Broken.bmp")).is_none()
        );
        Ok(())
    }
}
