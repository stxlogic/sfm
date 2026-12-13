use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
use std::fs::File;
use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const FFMPEG: &str = "/usr/bin/ffmpeg";
const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) fn frame(file: File) -> Option<Vec<u8>> {
    // Pass an already checked, seekable file descriptor. Limit demuxers and
    // protocols so a playlist or external media reference cannot open another file.
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(FFMPEG);
    // A cancelled thumbnail kills the worker while FFmpeg may still be reading.
    let parent = std::process::id();
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ECANCELED));
            }
            Ok(())
        });
    }
    let mut child = command
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-max_alloc",
            "67108864",
            "-filter_threads",
            "1",
            "-threads",
            "1",
            "-max_pixels",
            "16777216",
            "-max_streams",
            "32",
            "-protocol_whitelist",
            "fd",
            "-format_whitelist",
            "mov,matroska,webm,avi",
            "-i",
            "fd:",
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            "scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease",
            "-threads",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .stdin(Stdio::from(file))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let output = collect_frame(&mut child);
    if output.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    output.filter(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
}

fn collect_frame(child: &mut Child) -> Option<Vec<u8>> {
    let mut pipe = child.stdout.take()?;
    let flags = fcntl_getfl(&pipe).ok()?;
    fcntl_setfl(&pipe, flags | OFlags::NONBLOCK).ok()?;

    let deadline = Instant::now() + PREVIEW_TIMEOUT;
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    while Instant::now() < deadline {
        match pipe.read(&mut buffer) {
            Ok(0) => {
                if let Some(status) = child.try_wait().ok()? {
                    return status.success().then_some(bytes);
                }
            }
            Ok(count) => {
                if bytes.len() + count > MAX_THUMBNAIL_BYTES {
                    return None;
                }
                bytes.extend_from_slice(&buffer[..count]);
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => return None,
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}
