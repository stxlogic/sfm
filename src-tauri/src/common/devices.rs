use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    name: String,
    path: Option<String>,
    root_path: Option<String>,
    kind: &'static str,
    mounted: bool,
    mount_id: Option<String>,
    unmount_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    eject_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format_id: Option<String>,
}

#[cfg(windows)]
pub fn watch_windows_devices(window: &tauri::WebviewWindow) -> Result<(), String> {
    use tauri::Emitter;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, WM_DEVICECHANGE,
            WM_NCDESTROY,
        },
    };

    unsafe extern "system" fn device_message(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        let window = data as *mut tauri::WebviewWindow;
        if message == WM_DEVICECHANGE
            && matches!(
                wparam as u32,
                DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE | DBT_DEVNODES_CHANGED
            )
        {
            let target = unsafe { (*window).clone() };
            let _ = target.emit_to(target.label(), "devices-changed", ());
        }
        if message == WM_NCDESTROY {
            unsafe {
                RemoveWindowSubclass(hwnd, Some(device_message), id);
                drop(Box::from_raw(window));
            }
        }
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    let handle = window.hwnd().map_err(|error| error.to_string())?.0;
    let data = Box::into_raw(Box::new(window.clone()));
    if unsafe { SetWindowSubclass(handle as _, Some(device_message), 1, data as usize) } == 0 {
        unsafe { drop(Box::from_raw(data)) };
        return Err("Windows device-change notifications are unavailable".into());
    }
    Ok(())
}

#[cfg(windows)]
impl Device {
    pub(super) fn windows_share(
        name: String,
        path: String,
        address: String,
        local: Option<String>,
    ) -> Self {
        let unmount_id = local.is_none().then_some(address);
        let visible_path = local
            .map(|drive| format!("{drive}\\"))
            .unwrap_or_else(|| path.clone());
        Self {
            name,
            path: Some(visible_path),
            root_path: Some(path),
            kind: "network",
            mounted: true,
            mount_id: None,
            unmount_id,
            eject_id: None,
            format_id: None,
        }
    }

    pub(super) fn windows_remote_path(&self) -> Option<&str> {
        self.root_path.as_deref()
    }
}

#[derive(Serialize)]
pub struct DiskSpace {
    total: u64,
    available: u64,
}

#[cfg(target_os = "linux")]
pub(crate) fn check_write_space(directory: &std::fs::File, required: u64) -> std::io::Result<()> {
    check_available_space(available_write_space(directory), required)
}

#[cfg(target_os = "linux")]
pub(crate) fn available_write_space(directory: &std::fs::File) -> Option<u64> {
    let space = rustix::fs::fstatvfs(directory).ok()?;
    // Some providers report no usable capacity information.
    (space.f_blocks > 0 && space.f_frsize > 0)
        .then(|| space.f_bavail.saturating_mul(space.f_frsize))
}

#[cfg(windows)]
pub(crate) fn check_write_space(directory: &std::path::Path, required: u64) -> std::io::Result<()> {
    let available = directory
        .to_str()
        .and_then(|path| disk_space(path, true).ok())
        .map(|space| space.available);
    check_available_space(available, required)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn check_available_space(available: Option<u64>, required: u64) -> std::io::Result<()> {
    let Some(available) = available else {
        return Ok(());
    };
    if required > available {
        return Err(std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            format!("Not enough space on the destination: {required} bytes needed, {available} bytes available ({} bytes short)", required - available),
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn filesystem_uri(path: &str, is_home: bool, mounts: &[MountFiles]) -> Result<String, String> {
    use gio::prelude::*;

    if path == "/" || is_home {
        return Ok(gio::File::for_path(path).uri().to_string());
    }
    mounts
        .iter()
        .take(128)
        .find(|files| files.path().as_deref() == Some(path))
        .map(|files| files.root.uri().to_string())
        .ok_or_else(|| "Device is no longer mounted.".to_owned())
}

#[cfg(target_os = "linux")]
pub fn disk_space(uri: &str, cancellable: &gio::Cancellable) -> Result<DiskSpace, String> {
    use gio::prelude::*;

    let info = gio::File::for_uri(uri)
        .query_filesystem_info("filesystem::size,filesystem::free", Some(cancellable))
        .map_err(|error| error.message().to_string())?;
    if !info.has_attribute("filesystem::size") || !info.has_attribute("filesystem::free") {
        return Err("The filesystem did not report disk space.".to_owned());
    }
    Ok(DiskSpace {
        total: info.attribute_uint64("filesystem::size"),
        available: info.attribute_uint64("filesystem::free"),
    })
}

#[cfg(any(target_os = "linux", windows))]
pub fn wait_for_disk_space(
    receiver: std::sync::mpsc::Receiver<Result<DiskSpace, String>>,
    timeout: std::time::Duration,
    cancel: impl FnOnce(),
) -> Result<DiskSpace, String> {
    receiver.recv_timeout(timeout).unwrap_or_else(|_| {
        cancel();
        Err("Disk space probe did not finish.".to_owned())
    })
}

#[cfg(windows)]
pub fn disk_space(path: &str, is_home: bool) -> Result<DiskSpace, String> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    if !is_home
        && !discover()?
            .iter()
            .any(|row| row.path.as_deref() == Some(path))
    {
        return Err("Device is no longer mounted.".to_owned());
    }
    let path: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let (mut available, mut total) = (0, 0);
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            &mut total,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(DiskSpace { total, available })
}

#[cfg(target_os = "linux")]
thread_local! {
    static VOLUME_MONITOR: gio::VolumeMonitor = gio::VolumeMonitor::get();
}

#[cfg(target_os = "linux")]
pub fn watch_changes(app: &tauri::AppHandle) {
    use gio::prelude::ObjectExt;
    use tauri::Emitter;

    VOLUME_MONITOR.with(|monitor| {
        for signal in [
            "drive-connected",
            "drive-disconnected",
            "drive-changed",
            "mount-added",
            "mount-removed",
            "mount-changed",
            "volume-added",
            "volume-removed",
            "volume-changed",
        ] {
            let app = app.clone();
            monitor.connect_local(signal, false, move |_| {
                let _ = app.emit("devices-changed", ());
                None
            });
        }
    });
}

#[cfg(target_os = "linux")]
pub fn wait_for_discovery(
    receiver: std::sync::mpsc::Receiver<Result<Vec<Device>, String>>,
    timeout: std::time::Duration,
) -> Result<Vec<Device>, String> {
    receiver
        .recv_timeout(timeout)
        .map_err(|error| format!("Device discovery failed: {error}"))?
}

#[cfg(target_os = "linux")]
pub(crate) struct MountFiles {
    pub root: gio::File,
    pub default: gio::File,
}

#[cfg(target_os = "linux")]
impl MountFiles {
    fn snapshot(mount: &gio::Mount) -> Self {
        use gio::prelude::*;
        Self {
            root: mount.root(),
            default: mount.default_location(),
        }
    }

    fn path(&self) -> Option<String> {
        use gio::prelude::*;
        // MTP exposes storage directories at the device root.
        let path = if self.root.has_uri_scheme("mtp") {
            self.root.path().or_else(|| self.default.path())
        } else {
            self.default.path().or_else(|| self.root.path())
        }?;
        path.into_os_string().into_string().ok()
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn mount_files() -> Vec<MountFiles> {
    use gio::prelude::*;
    VOLUME_MONITOR.with(|monitor| {
        monitor
            .mounts()
            .iter()
            .filter(|mount| !mount.is_shadowed())
            .map(MountFiles::snapshot)
            .collect()
    })
}

#[cfg(target_os = "linux")]
pub struct DeviceSnapshot {
    device: Device,
    files: Option<MountFiles>,
    block_device: Option<String>,
    can_mount: bool,
}

// Only access the monitor and its non-Send objects on the GTK thread.
#[cfg(target_os = "linux")]
pub fn snapshot() -> Vec<DeviceSnapshot> {
    use gio::prelude::*;
    VOLUME_MONITOR.with(|monitor| {
        let mut snapshots = Vec::new();
        for mount in monitor.mounts().into_iter().take(128) {
            if mount.is_shadowed() {
                continue;
            }
            let files = MountFiles::snapshot(&mount);
            let kind = match files.root.uri_scheme().as_deref() {
                Some("mtp" | "afc") => "phone",
                Some("file") | None => "disk",
                _ => "network",
            };
            let volume = (kind == "disk").then(|| mount.volume()).flatten();
            snapshots.push(DeviceSnapshot {
                device: Device {
                    name: mount.name().to_string(),
                    path: None,
                    root_path: None,
                    kind,
                    mounted: true,
                    mount_id: None,
                    unmount_id: unmount_id(&mount),
                    eject_id: (kind == "disk").then(|| mount_eject_id(&mount)).flatten(),
                    format_id: volume.as_ref().and_then(local_volume_id),
                },
                can_mount: false,
                files: Some(files),
                block_device: volume.as_ref().and_then(format_candidate),
            });
        }
        for volume in monitor.volumes().into_iter().take(128) {
            if volume.get_mount().is_some() {
                continue;
            }
            let phone = volume
                .activation_root()
                .is_some_and(|root| root.has_uri_scheme("mtp") || root.has_uri_scheme("afc"));
            snapshots.push(DeviceSnapshot {
                device: Device {
                    name: volume.name().to_string(),
                    path: None,
                    root_path: None,
                    kind: if phone { "phone" } else { "disk" },
                    mounted: false,
                    mount_id: volume
                        .can_mount()
                        .then(|| local_volume_id(&volume))
                        .flatten(),
                    unmount_id: None,
                    eject_id: volume_eject_id(&volume),
                    format_id: local_volume_id(&volume),
                },
                can_mount: volume.can_mount(),
                files: None,
                block_device: format_candidate(&volume),
            });
        }
        snapshots
    })
}

#[cfg(target_os = "linux")]
pub fn discover(snapshots: Vec<DeviceSnapshot>) -> Vec<Device> {
    use gio::prelude::*;
    use std::collections::HashSet;

    let mut seen = HashSet::new();
    let mut devices = Vec::new();
    let formatter_available = disk_formatter().is_some();
    let network_mounts: HashSet<_> = gio::UnixMountEntry::mounts()
        .0
        .iter()
        .filter(|entry| network_filesystem(&entry.fs_type()))
        .map(gio::UnixMountEntry::unix_mount_get_mount_path)
        .collect();
    for DeviceSnapshot {
        mut device,
        files,
        block_device,
        can_mount,
    } in snapshots
    {
        if let Some(files) = files {
            let uri = files.root.uri().to_string();
            if !seen.insert(uri.clone()) {
                continue;
            }
            let root_path = files.root.path();
            if device.kind == "disk"
                && root_path
                    .as_ref()
                    .is_some_and(|p| network_mounts.contains(p))
            {
                device.kind = "network";
                device.eject_id = None;
                device.format_id = None;
            }
            let provider = crate::parse_network_location(&uri).ok().map(|_| uri);
            device.path = files.path().or_else(|| provider.clone());
            device.root_path = root_path
                .and_then(|p| p.into_os_string().into_string().ok())
                .or(provider);
        }
        if !formatter_available || block_device.and_then(format_block_device).is_none() {
            device.format_id = None;
        }
        if device.mounted || can_mount || device.eject_id.is_some() || device.format_id.is_some() {
            devices.push(device);
        }
    }
    devices.sort_by_key(|device| device.name.to_lowercase());
    devices
}

#[cfg(target_os = "linux")]
pub(crate) fn network_filesystem(filesystem: &str) -> bool {
    matches!(
        filesystem,
        "cifs"
            | "smb3"
            | "nfs"
            | "nfs4"
            | "sshfs"
            | "fuse.sshfs"
            | "davfs"
            | "fuse.davfs"
            | "9p"
            | "ceph"
            | "afs"
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn filesystem_type(path: &std::path::Path) -> Option<String> {
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    filesystem_type_from_mountinfo(path, &mountinfo)
}

#[cfg(target_os = "linux")]
fn filesystem_type_from_mountinfo(path: &std::path::Path, mountinfo: &str) -> Option<String> {
    use std::os::unix::ffi::OsStringExt;

    mountinfo
        .lines()
        .filter_map(|line| {
            let (mount_fields, filesystem_fields) = line.split_once(" - ")?;
            let mount = mount_fields.split_whitespace().nth(4)?;
            let filesystem = filesystem_fields.split_whitespace().next()?;
            let mut decoded = Vec::new();
            let mut bytes = mount.as_bytes().iter().copied();
            while let Some(byte) = bytes.next() {
                if byte == b'\\' {
                    let digits = [bytes.next()?, bytes.next()?, bytes.next()?];
                    decoded.push(u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 8).ok()?);
                } else {
                    decoded.push(byte);
                }
            }
            let mount = std::path::PathBuf::from(std::ffi::OsString::from_vec(decoded));
            path.starts_with(&mount)
                .then_some((mount.as_os_str().len(), filesystem.to_owned()))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, filesystem)| filesystem)
}

#[cfg(target_os = "linux")]
fn unmount_id(mount: &gio::Mount) -> Option<String> {
    use gio::prelude::*;
    let root = mount.root();
    (mount.can_unmount()
        && !mount.is_shadowed()
        && (!root.has_uri_scheme("file")
            || root.path().as_deref() != Some(std::path::Path::new("/"))))
    .then(|| root.uri().to_string())
}

#[cfg(target_os = "linux")]
fn mount_eject_id(mount: &gio::Mount) -> Option<String> {
    use gio::prelude::*;
    let root = mount.root();
    let path = root.path()?;
    (root.has_uri_scheme("file")
        && !mount.is_shadowed()
        && path != std::path::Path::new("/")
        && can_remove_device(mount.can_eject(), mount.drive().as_ref()))
    .then(|| root.uri().to_string())
}

#[cfg(target_os = "linux")]
fn can_remove_device(can_eject: bool, drive: Option<&gio::Drive>) -> bool {
    use gio::prelude::*;
    if let Some(drive) = drive {
        if drive.volumes().iter().any(|volume| {
            volume.get_mount().is_some_and(|mount| {
                mount.root().path().as_deref() == Some(std::path::Path::new("/"))
            })
        }) {
            return false;
        }
        can_eject || drive.can_eject() || can_power_off(drive)
    } else {
        can_eject
    }
}

#[cfg(target_os = "linux")]
fn can_power_off(drive: &gio::Drive) -> bool {
    use gio::prelude::*;
    drive.can_stop() && drive.start_stop_type() == gio::DriveStartStopType::Shutdown
}

#[cfg(target_os = "linux")]
fn volume_eject_id(volume: &gio::Volume) -> Option<String> {
    use gio::prelude::*;
    if volume.get_mount().is_some()
        || !can_remove_device(volume.can_eject(), volume.drive().as_ref())
        || volume
            .activation_root()
            .is_some_and(|root| !root.has_uri_scheme("file"))
    {
        return None;
    }
    local_volume_id(volume)
}

#[cfg(target_os = "linux")]
pub fn eject_device(
    id: &str,
    parent: &impl gtk::prelude::IsA<gtk::Window>,
    finish: impl FnOnce(Result<(), String>) + 'static,
) {
    use gio::prelude::*;

    let operation = gtk::MountOperation::new(Some(parent));
    let done = move |result: Result<(), gio::glib::Error>| {
        finish(result.map_err(|error| error.message().to_string()))
    };
    let (mounts, volumes) = VOLUME_MONITOR.with(|monitor| {
        (
            monitor
                .mounts()
                .into_iter()
                .filter(|mount| mount_eject_id(mount).as_deref() == Some(id))
                .collect::<Vec<_>>(),
            monitor
                .volumes()
                .into_iter()
                .filter(|volume| volume_eject_id(volume).as_deref() == Some(id))
                .collect::<Vec<_>>(),
        )
    });
    let drive = match (mounts.as_slice(), volumes.as_slice()) {
        ([mount], []) if mount.can_eject() => {
            return mount.eject_with_operation(
                gio::MountUnmountFlags::NONE,
                Some(&operation),
                gio::Cancellable::NONE,
                done,
            )
        }
        ([], [volume]) if volume.can_eject() => {
            return volume.eject_with_operation(
                gio::MountUnmountFlags::NONE,
                Some(&operation),
                gio::Cancellable::NONE,
                done,
            )
        }
        ([mount], []) => mount.drive(),
        ([], [volume]) => volume.drive(),
        _ => None,
    };
    match drive {
        Some(drive) if drive.can_eject() => drive.eject_with_operation(
            gio::MountUnmountFlags::NONE,
            Some(&operation),
            gio::Cancellable::NONE,
            done,
        ),
        Some(drive) if can_power_off(&drive) => drive.stop(
            gio::MountUnmountFlags::NONE,
            Some(&operation),
            gio::Cancellable::NONE,
            done,
        ),
        _ => done(Err(gio::glib::Error::new(
            gio::IOErrorEnum::NotFound,
            "This device is no longer available to eject.",
        ))),
    }
}

#[cfg(target_os = "linux")]
pub fn unmount_device(
    id: &str,
    parent: &impl gtk::prelude::IsA<gtk::Window>,
    finish: impl FnOnce(Result<(), String>) + 'static,
) {
    use gio::prelude::*;

    let mount = VOLUME_MONITOR.with(|monitor| {
        let mut matches = monitor
            .mounts()
            .into_iter()
            .filter(|mount| unmount_id(mount).as_deref() == Some(id));
        let mount = matches.next()?;
        matches.next().is_none().then_some(mount)
    });
    let Some(mount) = mount else {
        finish(Err(
            "This device is no longer available to unmount.".to_owned()
        ));
        return;
    };
    let operation = gtk::MountOperation::new(Some(parent));
    mount.unmount_with_operation(
        gio::MountUnmountFlags::NONE,
        Some(&operation),
        gio::Cancellable::NONE,
        move |result| finish(result.map_err(|error| error.message().to_string())),
    );
}

#[cfg(target_os = "linux")]
fn local_volume_id(volume: &gio::Volume) -> Option<String> {
    use gio::prelude::*;
    if let Some(root) = volume.activation_root() {
        if root.has_uri_scheme("mtp") {
            return Some(root.uri().to_string());
        }
        if !root.has_uri_scheme("file") {
            return None;
        }
    }
    let device = volume.identifier("unix-device")?;
    Some(match volume.uuid() {
        Some(uuid) => format!("{device}:{uuid}"),
        None => device.to_string(),
    })
}

#[cfg(target_os = "linux")]
fn disk_formatter() -> Option<std::path::PathBuf> {
    gio::glib::find_program_in_path("gnome-disks").filter(|path| path.is_absolute())
}

#[cfg(target_os = "linux")]
fn format_candidate(volume: &gio::Volume) -> Option<String> {
    use gio::prelude::*;
    if volume
        .activation_root()
        .is_some_and(|root| !root.has_uri_scheme("file"))
    {
        return None;
    }
    let drive = volume.drive()?;
    if !(drive.is_removable() || drive.is_media_removable() || can_power_off(&drive))
        || drive.volumes().iter().any(|volume| {
            volume
                .get_mount()
                .and_then(|mount| mount.root().path())
                .is_some_and(|path| {
                    matches!(
                        path.to_str(),
                        Some("/" | "/boot" | "/boot/efi" | "/home" | "/usr" | "/var")
                    ) || path == gio::glib::home_dir()
                })
        })
    {
        return None;
    }

    volume.identifier("unix-device").map(|id| id.to_string())
}

#[cfg(target_os = "linux")]
fn format_block_device(path: String) -> Option<String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::path::Path;
    let device = Path::new(path.as_str());
    if device.parent() != Some(Path::new("/dev")) {
        return None;
    }
    let metadata = std::fs::symlink_metadata(device).ok()?;
    let major = rustix::fs::major(metadata.rdev());
    let minor = rustix::fs::minor(metadata.rdev());
    // Linux reserves block major 11 for SCSI optical drives.
    if !metadata.file_type().is_block_device() || major == 11 {
        return None;
    }
    let read_only = std::fs::read_to_string(format!("/sys/dev/block/{major}:{minor}/ro")).ok()?;
    (read_only.trim() == "0").then(|| path.to_string())
}

#[cfg(target_os = "linux")]
pub fn formatter_candidate(id: &str) -> Result<String, String> {
    use gio::prelude::*;
    VOLUME_MONITOR
        .with(|monitor| {
            let mut matches = monitor.volumes().into_iter().filter_map(|volume| {
                (local_volume_id(&volume).as_deref() == Some(id))
                    .then(|| format_candidate(&volume))
                    .flatten()
            });
            let device = matches.next()?;
            matches.next().is_none().then_some(device)
        })
        .ok_or_else(|| "This device is no longer available to format.".to_owned())
}

#[cfg(target_os = "linux")]
pub fn open_device_formatter(candidate: String) -> Result<(), String> {
    let formatter = disk_formatter().ok_or("GNOME Disks is unavailable.")?;
    let device =
        format_block_device(candidate).ok_or("This device is no longer available to format.")?;
    let mut child = std::process::Command::new(formatter)
        .args(["--format-device", "--block-device", &device])
        .spawn()
        .map_err(|error| format!("Could not open GNOME Disks: {error}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "linux")]
fn holds_usb_device(fds: &std::path::Path, device: &std::path::Path) -> bool {
    device.starts_with("/dev/bus/usb")
        && std::fs::read_dir(fds).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| std::fs::read_link(entry.path()).is_ok_and(|target| target == device))
        })
}

#[cfg(target_os = "linux")]
async fn kde_holds_phone(device: &str) -> Option<bool> {
    use gio::prelude::*;

    // Ask the bus for the existing owner. Contacting KDE directly could start MTP.
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    let reply = bus
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            Some(&("org.kde.kmtpd5",).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            500,
        )
        .await
        .ok()?;
    let (pid,) = reply.get::<(u32,)>()?;
    Some(holds_usb_device(
        std::path::Path::new(&format!("/proc/{pid}/fd")),
        std::path::Path::new(device),
    ))
}

#[cfg(target_os = "linux")]
pub fn mount_device(
    id: &str,
    parent: &impl gtk::prelude::IsA<gtk::Window>,
    finish: impl FnOnce(Result<String, String>) + 'static,
) {
    use gio::prelude::*;
    use std::time::Duration;

    let volume = VOLUME_MONITOR.with(|monitor| {
        let mut matches = monitor
            .volumes()
            .into_iter()
            .filter(|volume| local_volume_id(volume).as_deref() == Some(id));
        let volume = matches.next()?;
        matches.next().is_none().then_some(volume)
    });
    let Some(volume) = volume else {
        finish(Err("Device is no longer available.".to_owned()));
        return;
    };
    if volume.get_mount().is_some() {
        wait_for_mount_path(volume, finish);
        return;
    }
    if !volume.can_mount() {
        finish(Err("This device cannot be mounted.".to_owned()));
        return;
    }
    let operation = gtk::MountOperation::new(Some(parent));
    let cancellable = gio::Cancellable::new();
    let cancel_after_timeout = cancellable.clone();
    let timeout = gtk::glib::timeout_add_local_once(Duration::from_secs(60), move || {
        cancel_after_timeout.cancel()
    });
    let finished_volume = volume.clone();
    let mount_cancellable = cancellable.clone();
    volume.mount(
        gio::MountMountFlags::NONE,
        Some(&operation),
        Some(&mount_cancellable),
        move |result| {
            if !cancellable.is_cancelled() {
                timeout.remove();
            }
            if let Err(error) = result {
                if !error.matches(gio::IOErrorEnum::AlreadyMounted) {
                    if cancellable.is_cancelled() {
                        finish(Err("Device mount timed out.".to_owned()));
                    } else if let Some(device) = finished_volume
                        .activation_root()
                        .filter(|root| root.has_uri_scheme("mtp"))
                        .and_then(|_| finished_volume.identifier("unix-device"))
                    {
                        gio::glib::MainContext::default().spawn_local(async move {
                            if kde_holds_phone(&device).await == Some(true) {
                                finish(Err("KDE is using this phone. Finish transfers in Dolphin, then eject the phone there or sign out and back in.".to_owned()));
                            } else {
                                finish(Err(error.message().to_string()));
                            }
                        });
                    } else {
                        finish(Err(error.message().to_string()));
                    }
                    return;
                }
            }
            wait_for_mount_path(finished_volume, finish);
        },
    );
}

#[cfg(target_os = "linux")]
fn wait_for_mount_path(volume: gio::Volume, finish: impl FnOnce(Result<String, String>) + 'static) {
    use gio::glib::{self, MainContext};
    use gio::prelude::*;
    MainContext::default().spawn_local(async move {
        for attempt in 0..=10 {
            if attempt > 0 {
                glib::timeout_future(std::time::Duration::from_millis(200)).await;
            }
            let files = volume.get_mount().as_ref().map(MountFiles::snapshot);
            let mtp = volume
                .activation_root()
                .filter(|root| root.has_uri_scheme("mtp"));
            let path = crate::device_worker::resolve(move || {
                files
                    .and_then(|files| files.path())
                    .or_else(|| mtp?.path()?.into_os_string().into_string().ok())
            })
            .await;
            match path {
                Ok(Some(path)) => return finish(Ok(path)),
                Err(error) => return finish(Err(error)),
                Ok(None) => {}
            }
        }
        finish(Err(
            "Mounted, but the device has no filesystem path yet.".to_owned()
        ));
    });
}

#[cfg(windows)]
pub fn discover() -> Result<Vec<Device>, String> {
    use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;

    // This call returns a drive-letter mask without opening the volumes.
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut devices = super::windows_network::connected().unwrap_or_default();
    let shares: std::collections::HashSet<_> = devices
        .iter()
        .filter_map(|device| device.path.clone())
        .collect();
    devices.extend(
        (0..26)
            .filter(|index| mask & (1 << index) != 0)
            .filter_map(|index| {
                let letter = char::from(b'A' + index);
                let path = format!("{letter}:{}", std::path::MAIN_SEPARATOR);
                if shares.contains(&path) {
                    return None;
                }
                Some(Device {
                    name: format!("{letter}:"),
                    path: Some(path),
                    root_path: None,
                    kind: "disk",
                    mounted: true,
                    mount_id: None,
                    unmount_id: None,
                    eject_id: None,
                    format_id: None,
                })
            }),
    );
    Ok(devices)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn discover() -> Result<Vec<Device>, String> {
    Ok(Vec::new())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use gio::prelude::CancellableExt;
    use std::{sync::mpsc::sync_channel, time::Duration};

    #[test]
    #[ignore = "requires KDE to hold the USB device specified by SFM_KDE_MTP_DEVICE"]
    fn kde_mtp_conflict_detects_live_device() {
        let device = std::env::var("SFM_KDE_MTP_DEVICE").unwrap();
        assert_eq!(
            gio::glib::MainContext::default().block_on(kde_holds_phone(&device)),
            Some(true)
        );
    }

    #[test]
    fn kde_mtp_conflict_requires_the_same_open_usb_device() {
        use std::path::Path;
        let fds = tempfile::tempdir().unwrap();
        let phone = Path::new("/dev/bus/usb/001/018");
        let fd = fds.path().join("8");
        std::os::unix::fs::symlink(phone, &fd).unwrap();
        assert!(holds_usb_device(fds.path(), phone));
        assert!(!holds_usb_device(
            fds.path(),
            Path::new("/dev/bus/usb/001/019")
        ));
        std::fs::remove_file(fd).unwrap();
        assert!(!holds_usb_device(fds.path(), phone));
    }

    #[test]
    fn available_space_checks_handle_unknown_and_insufficient_capacity() {
        assert!(check_available_space(None, u64::MAX).is_ok());
        assert!(check_available_space(Some(10), 10).is_ok());
        let error = check_available_space(Some(9), 10).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
        assert!(error.to_string().contains("1 bytes short"));
    }

    #[test]
    fn mountinfo_filesystem_type_handles_optional_fields_and_nested_mounts() {
        let mountinfo = concat!(
            "41 30 0:38 / /mnt/share rw,relatime shared:700 - cifs server/share rw\n",
            "42 30 0:39 / /mnt/share/local rw,relatime - ext4 /dev/local rw\n",
            "43 30 0:40 / /mnt/network\\040share rw - nfs server:/share rw\n",
        );
        assert_eq!(
            filesystem_type_from_mountinfo(std::path::Path::new("/mnt/share/folder"), mountinfo)
                .as_deref(),
            Some("cifs")
        );
        assert_eq!(
            filesystem_type_from_mountinfo(
                std::path::Path::new("/mnt/share/local/folder"),
                mountinfo
            )
            .as_deref(),
            Some("ext4")
        );
        assert_eq!(
            filesystem_type_from_mountinfo(
                std::path::Path::new("/mnt/network share/folder"),
                mountinfo
            )
            .as_deref(),
            Some("nfs")
        );
    }

    #[test]
    fn stalled_discovery_discards_late_results_and_recovers() {
        let (late, receiver) = sync_channel(1);
        let error = wait_for_discovery(receiver, Duration::from_millis(10))
            .err()
            .unwrap();
        assert!(error.contains("timed out"));
        assert!(late.send(Ok(Vec::new())).is_err());

        let (sender, receiver) = sync_channel(1);
        let input = snapshot();
        crate::device_worker::post(move || sender.send(Ok(discover(input))).unwrap());
        let devices = wait_for_discovery(receiver, Duration::from_secs(3)).unwrap();
        assert!(devices.len() <= 256);
    }

    #[test]
    fn device_worker_resolves_snapshot_paths_and_deduplicates_mounts() {
        use gio::prelude::FileExt;
        let dir = tempfile::tempdir().unwrap();
        let root = gio::File::for_path(dir.path());
        let default = root.child("folder");
        let path = default.path().unwrap().to_str().unwrap().to_owned();
        let files = || MountFiles {
            root: root.clone(),
            default: default.clone(),
        };
        assert_eq!(
            filesystem_uri(&path, false, &[files()]).unwrap(),
            root.uri()
        );
        assert!(filesystem_uri(&path, false, &[]).is_err());
        let snapshot = || DeviceSnapshot {
            files: Some(files()),
            can_mount: false,
            block_device: None,
            device: Device {
                name: "Fixture".into(),
                path: None,
                root_path: None,
                kind: "disk",
                mounted: true,
                mount_id: None,
                unmount_id: None,
                eject_id: None,
                format_id: None,
            },
        };
        let input = vec![snapshot(), snapshot()];
        let devices =
            tauri::async_runtime::block_on(crate::device_worker::resolve(move || discover(input)))
                .unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].path.as_deref(), Some(path.as_str()));
        assert_eq!(devices[0].root_path.as_deref(), dir.path().to_str());
    }

    #[test]
    fn inaccessible_mount_does_not_block_another_capacity_probe() {
        use gio::prelude::FileExt;
        let root = tempfile::tempdir().unwrap();
        let missing = gio::File::for_path(root.path().join("detached")).uri();
        let cancel = gio::Cancellable::new();
        assert!(disk_space(&missing, &cancel).is_err());
        let mounted = gio::File::for_path(root.path()).uri();
        assert!(disk_space(&mounted, &cancel).unwrap().total > 0);
    }

    #[test]
    fn stalled_disk_space_probe_cancels_and_a_new_probe_can_succeed() {
        let cancellable = gio::Cancellable::new();
        let (_stalled, receiver) = sync_channel(1);
        let error =
            wait_for_disk_space(receiver, Duration::from_millis(10), || cancellable.cancel())
                .err()
                .expect("a stalled probe should time out");
        assert_eq!(error, "Disk space probe did not finish.");
        assert!(cancellable.is_cancelled());

        let (sender, receiver) = sync_channel(1);
        let uri = filesystem_uri("/", false, &[]).unwrap();
        sender
            .send(disk_space(&uri, &gio::Cancellable::new()))
            .unwrap();
        let space =
            wait_for_disk_space(receiver, Duration::ZERO, || panic!("retry timed out")).unwrap();
        assert!(space.total > 0);
        assert!(space.available <= space.total);
    }

    #[test]
    fn gio_reports_capacity_for_the_local_filesystem() {
        let space = disk_space(
            &filesystem_uri("/", false, &[]).unwrap(),
            &gio::Cancellable::new(),
        )
        .unwrap();
        assert!(space.total > 0);
        assert!(space.available <= space.total);
    }
    #[test]
    fn gio_reports_capacity_for_home_inside_a_mount() {
        let home = std::env::current_dir().unwrap();
        let path = home.to_str().unwrap();
        let uri = filesystem_uri(path, true, &[]).unwrap();
        let space = disk_space(&uri, &gio::Cancellable::new()).unwrap();
        assert!(space.total > 0);
        assert!(space.available <= space.total);
    }
}
