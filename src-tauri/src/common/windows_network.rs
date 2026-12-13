use super::devices::Device;
use crate::NetworkBrowseEntry;
use percent_encoding::percent_decode_str;
use std::collections::HashSet;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use tauri::Url;
use windows_sys::Win32::{
    Foundation::{
        ERROR_MORE_DATA, ERROR_NOT_CONNECTED, ERROR_NO_MORE_ITEMS, ERROR_NO_NETWORK, HANDLE, HWND,
    },
    NetworkManagement::{
        NetManagement::NetApiBufferFree,
        WNet::{
            WNetAddConnection3W, WNetCancelConnection2W, WNetCloseEnum, WNetEnumResourceW,
            WNetOpenEnumW, CONNECT_INTERACTIVE, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_ANY,
            RESOURCETYPE_DISK, RESOURCEUSAGE_CONTAINER, RESOURCE_CONNECTED, RESOURCE_GLOBALNET,
        },
    },
    Networking::WinSock::RESOURCEDISPLAYTYPE_SERVER,
    Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE},
};

static CONNECTION_OPERATION: Mutex<()> = Mutex::new(());

fn decode(value: &str) -> Result<String, String> {
    let decoded = percent_decode_str(value)
        .decode_utf8()
        .map_err(|_| "Invalid SMB address encoding.")?;
    if decoded.contains('\0') {
        return Err("Invalid SMB address encoding.".into());
    }
    Ok(decoded.into_owned())
}

fn server_name(uri: &Url) -> Result<String, String> {
    if uri.scheme() != "smb" {
        return Err("Windows network connections support SMB shares.".into());
    }
    if uri.port().is_some_and(|port| port != 445) {
        return Err("Windows SMB uses port 445.".into());
    }
    let host = uri.host_str().ok_or("Enter an SMB server.")?;
    if let Some(ipv6) = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
    {
        return Ok(format!("{}.ipv6-literal.net", ipv6.replace(':', "-")));
    }
    if !host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return Err("Invalid SMB server name.".into());
    }
    Ok(host.to_ascii_lowercase())
}

fn unc_paths(uri: &Url) -> Result<(String, String), String> {
    let host = server_name(uri)?;
    let segments = uri
        .path()
        .trim_end_matches('/')
        .strip_prefix('/')
        .unwrap_or("");
    if segments.is_empty() {
        return Err("Enter an SMB share, such as server/share.".into());
    }
    let mut segments = segments.split('/').map(|part| {
        let part = decode(part)?;
        crate::validate_entry_name(&part)
            .map_err(|_| "Invalid SMB share or folder name.".to_owned())?;
        Ok::<_, String>(part)
    });
    let share = segments.next().expect("nonempty SMB path")?;
    let root = format!(r"\\{host}\{share}");
    let mut path = root.clone();
    for segment in segments {
        path.push('\\');
        path.push_str(&segment?);
    }
    crate::validate_local_path(&path)?;
    Ok((root, path))
}

pub fn resolve(uri: &Url) -> Result<String, String> {
    unc_paths(uri).map(|(_, path)| path)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn error(code: u32) -> String {
    io::Error::from_raw_os_error(code as i32).to_string()
}

pub fn connect(uri: &Url, owner: Option<isize>, password: Option<&str>) -> Result<String, String> {
    let (root, path) = unc_paths(uri)?;
    let _operation = CONNECTION_OPERATION
        .try_lock()
        .map_err(|_| "Another network connection is in progress.")?;
    let mut remote = wide(&root);
    let username = decode(uri.username())?;
    let username = (!username.is_empty()).then(|| wide(&username));
    let password = password.map(wide);
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpRemoteName: remote.as_mut_ptr(),
        ..Default::default()
    };
    let status = unsafe {
        WNetAddConnection3W(
            owner.map_or(null_mut(), |window| window as HWND),
            &resource,
            password.as_ref().map_or(null(), |value| value.as_ptr()),
            username.as_ref().map_or(null(), |value| value.as_ptr()),
            CONNECT_TEMPORARY
                | if owner.is_some() {
                    CONNECT_INTERACTIVE
                } else {
                    0
                },
        )
    };
    if status != 0 {
        return Err(error(status));
    }
    Ok(path)
}

pub fn disconnect(uri: &Url) -> Result<(), String> {
    let (root, path) = unc_paths(uri)?;
    if root != path || !uri.username().is_empty() {
        return Err("Expected a connected SMB share.".into());
    }
    let _operation = CONNECTION_OPERATION
        .try_lock()
        .map_err(|_| "Another network connection is in progress.")?;
    let status = unsafe { WNetCancelConnection2W(wide(&root).as_ptr(), 0, 0) };
    match status {
        0 | ERROR_NOT_CONNECTED => Ok(()),
        code => Err(error(code)),
    }
}

// Network providers return null-terminated strings owned by their enumeration buffer.
unsafe fn resource_name(value: *const u16) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let length = (0..32_768).find(|&index| *value.add(index) == 0)?;
    String::from_utf16(std::slice::from_raw_parts(value, length)).ok()
}

fn smb_url(server: &str, share: Option<&str>) -> Option<Url> {
    let mut uri = Url::parse("smb://placeholder/").ok()?;
    uri.set_host(Some(server)).ok()?;
    server_name(&uri).ok()?;
    if let Some(share) = share {
        crate::validate_entry_name(share).ok()?;
        uri.path_segments_mut().ok()?.clear().push(share);
    }
    Some(uri)
}

fn unc_resource(path: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = path.strip_prefix(r"\\")?.trim_end_matches('\\').split('\\');
    let server = parts.next()?;
    let share = parts.next();
    if server.is_empty() || share == Some("") || parts.next().is_some() {
        return None;
    }
    Some((server, share))
}

struct Enumeration(HANDLE);

impl Drop for Enumeration {
    fn drop(&mut self) {
        unsafe { WNetCloseEnum(self.0) };
    }
}

fn enumerate(
    scope: u32,
    parent: Option<&NETRESOURCEW>,
    mut entry: impl FnMut(&NETRESOURCEW) -> bool,
) -> Result<(), String> {
    let mut handle = null_mut();
    let status = unsafe {
        WNetOpenEnumW(
            scope,
            RESOURCETYPE_ANY,
            0,
            parent.map_or(null(), |resource| resource),
            &mut handle,
        )
    };
    if status == ERROR_NO_NETWORK {
        return Ok(());
    }
    if status != 0 {
        return Err(error(status));
    }
    let handle = Enumeration(handle);
    // NETRESOURCEW records contain pointers and require pointer alignment.
    let mut buffer = vec![0usize; 16 * 1024 / size_of::<usize>()];
    for _ in 0..32 {
        let mut bytes = (buffer.len() * size_of::<usize>()) as u32;
        let mut count = u32::MAX;
        let status = unsafe {
            WNetEnumResourceW(handle.0, &mut count, buffer.as_mut_ptr().cast(), &mut bytes)
        };
        match status {
            ERROR_NO_MORE_ITEMS => break,
            ERROR_MORE_DATA
                if bytes <= 1024 * 1024 && bytes as usize > buffer.len() * size_of::<usize>() =>
            {
                buffer.resize((bytes as usize).div_ceil(size_of::<usize>()), 0);
            }
            0 if count as usize
                <= buffer.len() * size_of::<usize>() / size_of::<NETRESOURCEW>() =>
            {
                if count == 0 {
                    break;
                }
                let records = unsafe {
                    std::slice::from_raw_parts(
                        buffer.as_ptr().cast::<NETRESOURCEW>(),
                        count as usize,
                    )
                };
                if !records.iter().all(&mut entry) {
                    break;
                }
            }
            _ => return Err(error(status)),
        }
    }
    Ok(())
}

pub fn connected() -> Result<Vec<Device>, String> {
    let mut devices = Vec::new();
    enumerate(RESOURCE_CONNECTED, None, |resource| {
        if resource.dwType != RESOURCETYPE_DISK {
            return true;
        }
        let Some(path) = (unsafe { resource_name(resource.lpRemoteName) }) else {
            return true;
        };
        let Some((host, Some(share))) = unc_resource(&path) else {
            return true;
        };
        let (Some(address), Ok(())) = (
            smb_url(host, Some(share)),
            crate::validate_local_path(&path),
        ) else {
            return true;
        };
        let local = unsafe { resource_name(resource.lpLocalName) }.filter(|name| !name.is_empty());
        devices.push(Device::windows_share(
            format!("{share} on {}", host.to_ascii_lowercase()),
            path,
            address.into(),
            local,
        ));
        devices.len() < 256
    })?;
    Ok(devices)
}

fn discover_servers(
    parent: Option<&NETRESOURCEW>,
    remaining: &mut usize,
    depth: usize,
    servers: &mut HashSet<String>,
) -> Result<(), String> {
    if *remaining == 0 || depth > 4 {
        return Ok(());
    }
    *remaining -= 1;
    enumerate(RESOURCE_GLOBALNET, parent, |resource| {
        if resource.dwDisplayType == RESOURCEDISPLAYTYPE_SERVER {
            if let Some(path) = unsafe { resource_name(resource.lpRemoteName) } {
                if let Some((server, None)) = unc_resource(&path) {
                    if let Some(uri) = smb_url(server, None) {
                        servers.insert(uri.to_string());
                    }
                }
            }
        } else if resource.dwUsage & RESOURCEUSAGE_CONTAINER != 0 {
            let _ = discover_servers(Some(resource), remaining, depth + 1, servers);
        }
        servers.len() < 128
    })
}

pub fn browse(server: Option<&Url>) -> Result<Vec<NetworkBrowseEntry>, String> {
    if let Some(uri) = server {
        return browse_shares(uri);
    }
    let mut servers = HashSet::new();
    for device in connected().unwrap_or_default() {
        if let Some(path) = device.windows_remote_path() {
            if let Some((host, _)) = unc_resource(path) {
                if let Some(uri) = smb_url(host, None) {
                    servers.insert(uri.to_string());
                }
            }
        }
    }
    let discovered = discover_servers(None, &mut 24, 0, &mut servers);
    if servers.is_empty() {
        discovered?;
    }
    let mut entries: Vec<_> = servers
        .into_iter()
        .filter_map(|address| {
            let name = Url::parse(&address).ok()?.host_str()?.to_ascii_lowercase();
            Some(NetworkBrowseEntry {
                name,
                address,
                server: true,
            })
        })
        .collect();
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(entries)
}

struct ShareBuffer(*mut u8);

impl Drop for ShareBuffer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { NetApiBufferFree(self.0.cast()) };
        }
    }
}

fn browse_shares(uri: &Url) -> Result<Vec<NetworkBrowseEntry>, String> {
    let host = server_name(uri)?;
    if !matches!(uri.path(), "" | "/") || !uri.username().is_empty() {
        return Err("Enter an SMB server without a share or credentials.".into());
    }
    let server = wide(&format!(r"\\{host}"));
    let (mut count, mut total, mut resume) = (0, 0, 0);
    let mut entries = Vec::new();
    for _ in 0..8 {
        let mut buffer = ShareBuffer(null_mut());
        let status = unsafe {
            NetShareEnum(
                server.as_ptr(),
                1,
                &mut buffer.0,
                64 * 1024,
                &mut count,
                &mut total,
                &mut resume,
            )
        };
        if status != 0 && status != ERROR_MORE_DATA {
            return Err(error(status));
        }
        if count != 0 && !buffer.0.is_null() {
            let shares = unsafe {
                std::slice::from_raw_parts(buffer.0.cast::<SHARE_INFO_1>(), count as usize)
            };
            for share in shares {
                if share.shi1_type != STYPE_DISKTREE {
                    continue;
                }
                let Some(name) = (unsafe { resource_name(share.shi1_netname) }) else {
                    continue;
                };
                if !name.ends_with('$') {
                    if let Some(address) = smb_url(uri.host_str().unwrap_or(&host), Some(&name)) {
                        entries.push(NetworkBrowseEntry {
                            name,
                            address: address.into(),
                            server: false,
                        });
                    }
                }
            }
        }
        if status == 0 || count == 0 {
            break;
        }
    }
    entries.sort_by_cached_key(|entry| entry.name.to_lowercase());
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smb_paths_preserve_share_case_and_decode_folders() {
        let uri = crate::parse_network_location(
            "smb://DOMAIN%5CUser@SERVER-PI3:445/Projects/My%20Files/",
        )
        .unwrap();
        let (root, path) = unc_paths(&uri).unwrap();
        assert_eq!(root, r"\\server-pi3\Projects");
        assert_eq!(path, r"\\server-pi3\Projects\My Files");
        assert_eq!(decode(uri.username()).unwrap(), r"DOMAIN\User");
        assert_eq!(
            smb_url("server-pi3", Some("Projects #1")).unwrap().as_str(),
            "smb://server-pi3/Projects%20%231"
        );
    }

    #[test]
    fn smb_paths_reject_invalid_ports_and_encoded_path_separators() {
        for address in [
            "smb://server:1445/Projects",
            "smb://server/",
            "smb://server/Projects%5CLocal",
            "smb://server/Projects%2FLocal",
            "sftp://server/Projects",
        ] {
            assert!(
                resolve(&crate::parse_network_location(address).unwrap()).is_err(),
                "{address}"
            );
        }
        let nul = "smb://server/Projects%00";
        assert!(crate::parse_network_location(nul).is_err());
        assert!(resolve(&Url::parse(nul).unwrap()).is_err());
    }
}
