use base64::{engine::general_purpose::STANDARD, Engine};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SVG_BYTES: u64 = 1024 * 1024;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub struct PreviewPermit;

impl PreviewPermit {
    pub fn acquire() -> Option<Self> {
        ACTIVE
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 4).then_some(n + 1)
            })
            .ok()
            .map(|_| Self)
    }
}

impl Drop for PreviewPermit {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Read previews from regular local files in the command's blocking worker.
/// SVG is returned for an isolated <img> context.
#[cfg(test)]
pub fn read_preview(path: &Path) -> Option<String> {
    read_cached(path, None)
}

pub(super) fn read_cached(path: &Path, cache: Option<&Path>) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    #[cfg(windows)]
    if matches!(extension.as_str(), "mp4" | "mov" | "webm" | "mkv" | "avi") {
        return super::windows_shell::thumbnail(path, 512 * 1024 * 1024);
    }
    #[cfg(target_os = "linux")]
    if matches!(extension.as_str(), "mp4" | "mov" | "webm" | "mkv" | "avi") {
        let file = open_preview_source(path)?;
        let before = file.metadata().ok()?;
        if !before.is_file() || before.len() == 0 {
            return None;
        }
        let png = super::video_preview::frame(file.try_clone().ok()?)?;
        let after = file.metadata().ok()?;
        return (before.len() == after.len() && before.modified().ok() == after.modified().ok())
            .then(|| format!("data:image/png;base64,{}", STANDARD.encode(png)));
    }
    let decoder = match extension.as_str() {
        "svg" => "svg",
        "png" => "png",
        "jpg" | "jpeg" => "jpeg",
        "gif" => "gif",
        "bmp" => "bmp",
        "webp" => "webp",
        "ico" => "ico",
        _ => return None,
    };
    let limit = if decoder == "svg" {
        MAX_SVG_BYTES
    } else {
        MAX_SOURCE_BYTES
    };
    let file = open_preview_source(path)?;
    let before = file.metadata().ok()?;
    if !before.is_file() || before.len() == 0 || before.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    (&file).take(limit + 1).read_to_end(&mut bytes).ok()?;
    let after = file.metadata().ok()?;
    if bytes.len() as u64 > limit
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return None;
    }
    if decoder == "svg" {
        if !bounded_svg(&bytes) {
            return None;
        }
        // Never inject this markup into the document or pass it to a native SVG
        // decoder which could resolve local file references.
        return Some(format!(
            "data:image/svg+xml;base64,{}",
            STANDARD.encode(bytes)
        ));
    }
    if !raster_signature(&bytes, decoder) {
        return None;
    }
    let input = if decoder == "ico" {
        icon_source(&bytes)?
    } else {
        bounded_raster(&bytes, decoder).then_some(bytes.as_slice())?
    };
    #[cfg(windows)]
    if decoder != "png" {
        return super::windows_shell::thumbnail(path, MAX_SOURCE_BYTES);
    }
    let decoder = if decoder == "ico" && raster_signature(input, "png") {
        "png"
    } else {
        decoder
    };
    super::preview_cache::cached(cache, decoder, input, || raster_preview(input, decoder))
}

fn open_preview_source(path: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    options.open(path).ok()
}

// Bound structural work before passing SVG to the webview. This is a
// complexity check, not a sanitizer. The isolated image context is essential.
fn bounded_svg(bytes: &[u8]) -> bool {
    use quick_xml::{events::Event, Reader};
    let Ok(xml) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let (mut depth, mut elements, mut uses, mut filters) = (0, 0, 0, 0);
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                let local = tag.local_name();
                if depth == 0 && (elements != 0 || local.as_ref() != "svg") {
                    return false;
                }
                depth += 1;
                elements += 1;
                // References can multiply geometry and filter primitives can
                // each require an intermediate rendering surface.
                if local.as_ref() == "use" {
                    uses += 1;
                }
                if local.as_ref().starts_with("fe") {
                    filters += 1;
                }
                if depth > 64 || elements > 4096 || uses > 256 || filters > 64 {
                    return false;
                }
            }
            Ok(Event::End(_)) => depth -= 1,
            Ok(Event::DocType(_)) | Err(_) => return false,
            Ok(Event::Eof) => return depth == 0 && elements != 0,
            _ => {}
        }
    }
}

fn raster_signature(bytes: &[u8], decoder: &str) -> bool {
    match decoder {
        "png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "bmp" => bytes.starts_with(b"BM"),
        "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "ico" => bytes.starts_with(b"\0\0\x01\0"),
        _ => false,
    }
}

// A small compressed input can still require a large pixel allocation.
// Probe the header before handing it to the platform decoder or cache.
fn bounded_raster(bytes: &[u8], decoder: &str) -> bool {
    let (width, height) = if decoder == "bmp" {
        let Some(size) = bytes.get(14..).and_then(bitmap_dimensions) else {
            return false;
        };
        size
    } else {
        let Ok(size) = imagesize::blob_size(bytes) else {
            return false;
        };
        (size.width, size.height)
    };
    (1..=32_768).contains(&width)
        && (1..=32_768).contains(&height)
        && width * height <= 64 * 1024 * 1024
}

// BMP and classic ICO share a DIB header. A negative BMP height means top-down.
fn bitmap_dimensions(dib: &[u8]) -> Option<(usize, usize)> {
    let header = u32::from_le_bytes(dib.get(..4)?.try_into().ok()?);
    if header == 12 {
        let width = u16::from_le_bytes(dib.get(4..6)?.try_into().ok()?);
        let height = u16::from_le_bytes(dib.get(6..8)?.try_into().ok()?);
        return Some((width as usize, height as usize));
    }
    if header < 40 || header as usize > dib.len() {
        return None;
    }
    let width = u32::from_le_bytes(dib[4..8].try_into().ok()?);
    let height = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    Some((width as usize, height.unsigned_abs() as usize))
}

// Check every embedded frame, including those the Windows Shell might select.
// On Linux prefer the largest embedded PNG when no ICO loader is installed.
fn icon_source(bytes: &[u8]) -> Option<&[u8]> {
    let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?) as usize;
    if !(1..=256).contains(&count) {
        return None;
    }
    let end = 6 + count * 16;
    let mut best = None;
    let mut area = 0;
    for entry in bytes.get(6..end)?.chunks_exact(16) {
        let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        if offset < end {
            return None;
        }
        let frame = bytes.get(offset..offset.checked_add(len)?)?;
        if raster_signature(frame, "png") {
            let size = imagesize::blob_size(frame).ok()?;
            if !(1..=256).contains(&size.width) || !(1..=256).contains(&size.height) {
                return None;
            }
            if size.width * size.height > area {
                area = size.width * size.height;
                best = Some(frame);
            }
        } else {
            let (width, height) = bitmap_dimensions(frame)?;
            // A DIB icon can include an AND mask below the color bitmap.
            if !(1..=256).contains(&width) || !(1..=512).contains(&height) {
                return None;
            }
        }
    }
    Some(best.unwrap_or(bytes))
}

#[cfg(target_os = "linux")]
fn raster_preview(bytes: &[u8], decoder: &str) -> Option<String> {
    use gdk_pixbuf::prelude::*;
    // Force a raster loader: a disguised SVG must not select the native SVG loader.
    let loader = gdk_pixbuf::PixbufLoader::with_type(decoder).ok()?;
    loader.connect_size_prepared(|loader, width, height| {
        let scale = (256.0 / f64::from(width.max(height).max(1))).min(1.0);
        loader.set_size(
            (f64::from(width) * scale).round().max(1.0) as i32,
            (f64::from(height) * scale).round().max(1.0) as i32,
        );
    });
    let result = loader.write(bytes);
    let closed = loader.close();
    result.ok()?;
    closed.ok()?;
    let pixbuf = loader.pixbuf()?.apply_embedded_orientation()?;
    if pixbuf.width() > 256 || pixbuf.height() > 256 {
        return None;
    }
    let png = pixbuf.save_to_bufferv("png", &[]).ok()?;
    (png.len() <= 512 * 1024).then(|| format!("data:image/png;base64,{}", STANDARD.encode(png)))
}

#[cfg(windows)]
fn raster_preview(bytes: &[u8], decoder: &str) -> Option<String> {
    if decoder != "png" {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: 32 * 1024 * 1024,
    });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let capacity = reader
        .output_buffer_size()
        .filter(|size| *size <= 32 * 1024 * 1024)?;
    let mut pixels = vec![0; capacity];
    let info = reader.next_frame(&mut pixels).ok()?;
    let (width, height) = (info.width as usize, info.height as usize);
    let scale = width.max(height).div_ceil(256).max(1);
    let (preview_width, preview_height) = (width.div_ceil(scale), height.div_ceil(scale));
    let channels = info.color_type.samples();
    let mut preview = Vec::with_capacity(preview_width * preview_height * channels);
    for y in (0..height).step_by(scale) {
        let row = y * info.line_size;
        for x in (0..width).step_by(scale) {
            let start = row + x * channels;
            preview.extend_from_slice(pixels.get(start..start + channels)?);
        }
    }
    let mut encoded = Vec::new();
    let mut encoder = png::Encoder::new(&mut encoded, preview_width as u32, preview_height as u32);
    encoder.set_color(info.color_type);
    encoder
        .write_header()
        .ok()?
        .write_image_data(&preview)
        .ok()?;
    (encoded.len() <= 512 * 1024)
        .then(|| format!("data:image/png;base64,{}", STANDARD.encode(encoded)))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn raster_preview(_bytes: &[u8], _decoder: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_dimensions_are_rejected_before_decoding() {
        let mut png = include_bytes!("../../../frontend/renderer/icons/file.png").to_vec();
        for (width, height, allowed) in [
            (8192u32, 8192u32, true),
            (8193, 8192, false),
            (0, 12, false),
            (1, 32769, false),
            (u32::MAX, u32::MAX, false),
        ] {
            png[16..20].copy_from_slice(&width.to_be_bytes());
            png[20..24].copy_from_slice(&height.to_be_bytes());
            assert_eq!(bounded_raster(&png, "png"), allowed);
        }
        let mut icon = vec![0, 0, 1, 0, 1, 0, 16, 16, 0, 0, 1, 0, 32, 0];
        icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
        icon.extend_from_slice(&22u32.to_le_bytes());
        icon.extend_from_slice(&png);
        assert!(icon_source(&icon).is_none());
        let mut gif = *b"GIF89a\x10\0\x10\0\0\0\0";
        assert!(bounded_raster(&gif, "gif"));
        gif[6..10].fill(0xff);
        assert!(!bounded_raster(&gif, "gif"));
    }

    #[test]
    fn damaged_or_unsupported_files_leave_no_cached_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        for (extension, bytes) in [
            ("png", b"\x89PNG\r\n\x1a\n".as_slice()),
            ("jpg", b"\xff\xd8\xff"),
            ("gif", b"GIF89a"),
            ("webp", b"RIFF\0\0\0\0WEBP"),
            ("bmp", b"BM"),
            ("ico", b"\0\0\x01\0\xff\xff"),
            ("tif", b"II*\0"),
            ("jpeg", b"<svg/>"),
        ] {
            let path = dir.path().join(format!("broken.{extension}"));
            std::fs::write(&path, bytes).unwrap();
            assert!(read_cached(&path, Some(&cache)).is_none(), "{extension}");
        }
        let sparse = dir.path().join("large.png");
        File::create(&sparse)
            .unwrap()
            .set_len(MAX_SOURCE_BYTES + 1)
            .unwrap();
        assert!(read_cached(&sparse, Some(&cache)).is_none());
        assert!(!cache.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cache_invalidates_same_size_same_timestamp_edits() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("edit.png");
        let cache = dir.path().join("cache");
        let image = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 32, 32).unwrap();
        let modified = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        let update = |color| {
            image.fill(color);
            let mut data = image.save_to_bufferv("png", &[]).unwrap();
            data.resize(1024, 0);
            std::fs::write(&source, data).unwrap();
            File::open(&source).unwrap().set_modified(modified).unwrap();
            read_cached(&source, Some(&cache)).unwrap()
        };
        let red = update(0xff0000ff);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        assert_eq!(read_cached(&source, Some(&cache)).unwrap(), red);
        assert_ne!(update(0x0000ffff), red);
    }

    #[cfg(windows)]
    #[test]
    fn windows_png_preview_is_bounded_and_rejects_corrupt_data() {
        let mut source = Vec::new();
        let mut encoder = png::Encoder::new(&mut source, 512, 128);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&vec![255; 512 * 128 * 3])
            .unwrap();
        let preview = raster_preview(&source, "png").unwrap();
        let bytes = STANDARD
            .decode(preview.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (256, 64));
        assert!(raster_preview(&source[..20], "png").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn video_preview_scales_a_frame_and_rejects_invalid_input() {
        use std::process::Command;

        let supports_fd = Command::new("/usr/bin/ffmpeg")
            .args(["-hide_banner", "-protocols"])
            .output()
            .is_ok_and(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line.trim() == "fd")
            });
        if !supports_fd {
            return;
        }
        let root = std::env::temp_dir().join(format!("sfm-video-preview-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let movie = root.join("Video # <example>.mp4");
        let status = Command::new("/usr/bin/ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=green:s=640x320",
                "-frames:v",
                "1",
                "-threads",
                "1",
                "-c:v",
                "mpeg4",
            ])
            .arg(&movie)
            .status()
            .unwrap();
        assert!(status.success());
        let preview = read_preview(&movie).unwrap();
        let bytes = STANDARD
            .decode(preview.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 256);
        assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 128);
        let playlist = root.join("Playlist.mp4");
        std::fs::write(
            &playlist,
            format!("#EXTM3U\n#EXTINF:1,Video\n{}\n", movie.display()),
        )
        .unwrap();
        assert!(read_preview(&playlist).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn svg_complexity_limits_apply_before_returning_preview_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drawing.svg");
        let preview = |body: &str| {
            std::fs::write(
                &path,
                format!("<svg xmlns='http://www.w3.org/2000/svg'>{body}</svg>"),
            )
            .unwrap();
            read_preview(&path)
        };
        for (node, limit) in [
            ("<path/>", 4095),
            ("<use href='#x'/>", 256),
            ("<feGaussianBlur/>", 64),
        ] {
            assert!(preview(&node.repeat(limit)).is_some());
            assert!(preview(&node.repeat(limit + 1)).is_none());
        }
        for depth in [63, 64] {
            let nested = format!("{}{}", "<g>".repeat(depth), "</g>".repeat(depth));
            assert_eq!(preview(&nested).is_some(), depth == 63);
        }
        for invalid in [
            "<svg>",
            "<svg><g></svg>",
            "<html/>",
            "<svg/><svg/>",
            "<!DOCTYPE svg [<!ENTITY a 'x'>]><svg>&a;</svg>",
        ] {
            assert!(!bounded_svg(invalid.as_bytes()), "{invalid}");
        }
    }

    #[test]
    fn bounded_regular_files_and_isolated_svg_data() {
        let root = std::env::temp_dir().join(format!(
            "sfm-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let svg = root.join("literal # (name).SVG");
        let markup = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
        std::fs::write(&svg, markup).unwrap();
        assert_eq!(
            read_preview(&svg),
            Some(format!(
                "data:image/svg+xml;base64,{}",
                STANDARD.encode(markup)
            ))
        );
        assert!(read_preview(&root).is_none());
        assert!(read_preview(&root.join("missing.svg")).is_none());
        let large = root.join("large.svg");
        let file = std::fs::File::create(&large).unwrap();
        file.set_len(MAX_SVG_BYTES + 1).unwrap();
        assert!(read_preview(&large).is_none());
        let text = root.join("file.txt");
        std::fs::write(&text, markup).unwrap();
        assert!(read_preview(&text).is_none());
        #[cfg(target_os = "linux")]
        {
            use gdk_pixbuf::prelude::*;
            let png = root.join("wide.png");
            let image =
                gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 512, 128).unwrap();
            image.fill(0xff0000ff);
            image.savev(&png, "png", &[]).unwrap();
            let data = read_preview(&png).unwrap();
            let bytes = STANDARD
                .decode(data.strip_prefix("data:image/png;base64,").unwrap())
                .unwrap();
            let loader = gdk_pixbuf::PixbufLoader::with_type("png").unwrap();
            loader.write(&bytes).unwrap();
            loader.close().unwrap();
            let result = loader.pixbuf().unwrap();
            assert_eq!((result.width(), result.height()), (256, 64));
            let ico = root.join("embedded.ico");
            let mut icon = vec![0, 0, 1, 0, 1, 0, 0, 64, 0, 0, 1, 0, 32, 0];
            icon.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            icon.extend_from_slice(&22_u32.to_le_bytes());
            icon.extend_from_slice(&bytes);
            std::fs::write(&ico, icon).unwrap();
            assert!(read_preview(&ico).is_some());
            std::fs::write(&png, markup).unwrap();
            assert!(read_preview(&png).is_none());
            std::fs::write(&png, b"corrupt image").unwrap();
            assert!(read_preview(&png).is_none());
            use std::os::unix::ffi::OsStrExt;
            let fifo = root.join("pipe.png");
            let name = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
            assert!(read_preview(&fifo).is_none());
        }
        let permits: Vec<_> = (0..4).map(|_| PreviewPermit::acquire().unwrap()).collect();
        assert!(PreviewPermit::acquire().is_none());
        drop(permits);
        assert!(PreviewPermit::acquire().is_some());
        std::fs::remove_dir_all(root).unwrap();
    }
}
