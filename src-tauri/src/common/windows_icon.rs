use base64::{engine::general_purpose::STANDARD, Engine};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, GDI_ERROR,
    },
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL},
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
    UI::{
        Shell::{
            SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
        },
        WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON},
    },
};

const SIZE: usize = 48;

fn lookup_name(extension: &str, directory: bool) -> Option<Vec<u16>> {
    if extension.len() > 64
        || !extension
            .chars()
            .all(|ch| ch.is_alphanumeric() || "_+-".contains(ch))
    {
        return None;
    }
    let name = if directory || extension.is_empty() {
        "item".to_owned()
    } else {
        format!("item.{extension}")
    };
    Some(name.encode_utf16().chain([0]).collect())
}

pub fn load(extension: &str, directory: bool) -> Option<String> {
    let name = lookup_name(extension, directory)?;
    let attributes = if directory {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let mut info = SHFILEINFOW::default();
    // The blocking worker initializes COM for the Shell call and releases it on the same thread.
    unsafe {
        if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return None;
        }
        let result = SHGetFileInfoW(
            name.as_ptr(),
            attributes,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        );
        let pixels = if result != 0 && !info.hIcon.is_null() {
            render_icon(info.hIcon)
        } else {
            None
        };
        if !info.hIcon.is_null() {
            DestroyIcon(info.hIcon);
        }
        CoUninitialize();
        let pixels = pixels?;
        let mut output = Vec::new();
        let mut encoder = png::Encoder::new(&mut output, SIZE as u32, SIZE as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&pixels)
            .ok()?;
        Some(format!("data:image/png;base64,{}", STANDARD.encode(output)))
    }
}

unsafe fn render_icon(icon: HICON) -> Option<Vec<u8>> {
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return None;
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: SIZE as i32,
        biHeight: -(SIZE as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
    };
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let result = (|| {
        if bitmap.is_null() || bits.is_null() {
            return None;
        }
        let original = SelectObject(dc, bitmap);
        if original.is_null() || original as isize == GDI_ERROR as isize {
            return None;
        }
        let render = |background| {
            // GdiFlush completes drawing before Rust reads or rewrites the DIB.
            std::ptr::write_bytes(bits.cast::<u8>(), background, SIZE * SIZE * 4);
            let drawn = DrawIconEx(
                dc,
                0,
                0,
                icon,
                SIZE as i32,
                SIZE as i32,
                0,
                null_mut(),
                DI_NORMAL,
            );
            if GdiFlush() == 0 || drawn == 0 {
                return None;
            }
            Some(std::slice::from_raw_parts(bits.cast::<u8>(), SIZE * SIZE * 4).to_vec())
        };
        // Rendering over black and white preserves both alpha-blended and mask-based icons.
        let pixels = render(0).zip(render(255)).map(|(dark, light)| {
            let mut rgba = Vec::with_capacity(dark.len());
            for (dark, light) in dark.chunks_exact(4).zip(light.chunks_exact(4)) {
                let alpha = 255 - light[1].saturating_sub(dark[1]);
                for index in [2, 1, 0] {
                    let channel = if alpha == 0 {
                        0
                    } else {
                        ((u32::from(dark[index]) * 255 + u32::from(alpha) / 2) / u32::from(alpha))
                            .min(255) as u8
                    };
                    rgba.push(channel);
                }
                rgba.push(alpha);
            }
            rgba
        });
        SelectObject(dc, original);
        pixels
    })();
    DeleteDC(dc);
    if !bitmap.is_null() {
        DeleteObject(bitmap);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_lookups_use_only_a_synthetic_name() {
        assert_eq!(
            lookup_name("txt", false),
            Some("item.txt\0".encode_utf16().collect())
        );
        assert_eq!(
            lookup_name("", true),
            Some("item\0".encode_utf16().collect())
        );
        for invalid in ["..", "txt\0", "C:\\file", "share/file", &"x".repeat(65)] {
            assert!(lookup_name(invalid, false).is_none());
        }
    }

    #[test]
    fn shell_renders_folder_and_file_type_icons_as_png() {
        const PREFIX: &str = "data:image/png;base64,";
        for (extension, directory) in [("", true), ("txt", false)] {
            let url = load(extension, directory).expect("Windows Shell icon");
            let png = STANDARD.decode(url.strip_prefix(PREFIX).unwrap()).unwrap();
            let mut reader = png::Decoder::new(std::io::Cursor::new(png))
                .read_info()
                .unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!((info.width, info.height), (SIZE as u32, SIZE as u32));
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
        }
    }
}
