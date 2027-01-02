//! Metering is a system policy. An interface or address is only part of
//! the settings key, never evidence of a fast or slow connection.

#[cfg(windows)]
fn cost() -> (String, bool) {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return (String::new(), true);
    };
    let name = profile.ProfileName().unwrap_or_default().to_string_lossy();
    let cheap = profile.GetConnectionCost().is_ok_and(|cost| {
        cost.NetworkCostType().ok() == Some(NetworkCostType::Unrestricted)
            && !cost.Roaming().unwrap_or(true)
            && !cost.OverDataLimit().unwrap_or(true)
    });
    (name, !cheap)
}

#[cfg(target_os = "macos")]
fn cost() -> (String, bool) {
    unsafe extern "C" {
        fn bae_expensive_path() -> bool;
    }
    // SAFETY: the synchronous wrapper has no arguments or borrowed state.
    (String::new(), unsafe { bae_expensive_path() })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn cost() -> (String, bool) {
    // No reliable system cost API here. Require explicit permission.
    (String::new(), true)
}

pub fn current() -> (String, bool) {
    let (name, metered) = cost();
    let mut connections: Vec<_> = bae_platform::system::addresses()
        .into_iter()
        .filter(|a| !a.internal)
        .map(|a| format!("{}:{}", a.connection, a.address))
        .collect();
    use bae_model::ColdSort as _;
    connections.cold_sort();
    let identity = format!("{name}\0{}\0{metered}", connections.join("\0"));
    (bae_model::asset::mounted::key(identity.as_bytes()), metered)
}

use bae_platform::system::Address;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::Path;

/// Classify the connected route without issuing a test read or a ping.
/// A private address across a VPN is not necessarily on a local subnet.
fn off_lan(ip: IpAddr, interfaces: &[Address]) -> bool {
    let ip = ip.to_canonical();
    if !bae_platform::invitation::usable_ip(ip) || interfaces.is_empty() {
        return false;
    }
    let mut known = false;
    for a in interfaces {
        if a.internal {
            continue;
        }
        if ip == a.address {
            return false;
        }
        let same = match (ip, a.address) {
            (IpAddr::V4(x), IpAddr::V4(y)) if (1..=32).contains(&a.prefix) => {
                (u32::from(x) ^ u32::from(y)).leading_zeros() >= u32::from(a.prefix)
            }
            (IpAddr::V6(x), IpAddr::V6(y)) if (1..=128).contains(&a.prefix) => {
                (u128::from(x) ^ u128::from(y)).leading_zeros() >= u32::from(a.prefix)
            }
            _ => continue,
        };
        known = true;
        if same
            && !a.connection.starts_with("utun")
            && !a.connection.to_ascii_lowercase().contains("tailscale")
        {
            return false;
        }
    }
    known
}

pub fn distant(project: &Path, peer: Option<&str>) -> bool {
    let source;
    let host = if let Some(address) = peer {
        if let Ok(socket) = address.parse::<SocketAddr>() {
            return off_lan(socket.ip(), &bae_platform::system::addresses());
        }
        address.rsplit_once(':').map_or(address, |(host, _)| host)
    } else {
        let Some(mount) = volume_source(project) else {
            return false;
        };
        source = mount;
        if source.starts_with("s3://") {
            return true;
        }
        let server = source
            .trim_start_matches(['/', '\\'])
            .split(['/', '\\'])
            .next()
            .unwrap_or_default();
        server
            .rsplit('@')
            .next()
            .unwrap_or_default()
            .trim_end_matches(':')
            .trim_matches(['[', ']'])
    };
    if host.is_empty() || host.ends_with(".local") {
        return false;
    }
    let all = bae_platform::system::addresses();
    if let Ok(ip) = host.parse() {
        return off_lan(ip, &all);
    }
    if !host.contains('.') {
        return false;
    }
    let Ok(mut addresses) = (host, 0).to_socket_addrs() else {
        return false;
    };
    let mut found = false;
    addresses.all(|a| {
        found = true;
        off_lan(a.ip(), &all)
    }) && found
}

#[cfg(windows)]
fn volume_source(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows_core::{PCWSTR, PWSTR};
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => {
            Some(server.to_str()?.to_owned())
        }
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let drive = [u16::from(letter), 58, 0];
            let mut out = [0; 1024];
            let mut len = out.len() as u32;
            // SAFETY: drive is NUL terminated and len is the output capacity in UTF-16 units.
            unsafe {
                WNetGetConnectionW(
                    PCWSTR(drive.as_ptr()),
                    Some(PWSTR(out.as_mut_ptr())),
                    &mut len,
                )
            }
            .ok()
            .ok()?;
            String::from_utf16(&out[..out.iter().position(|v| *v == 0)?]).ok()
        }
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn volume_source(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the kernel fills the full structure on success.
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: path is terminated and fs is writable.
    if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
        return None;
    }
    let kind: Vec<_> = fs
        .f_fstypename
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    if matches!(kind.as_slice(), b"s3fs" | b"goofys" | b"mountpoint-s3") {
        return Some("s3://".to_owned());
    }
    if fs.f_flags & (libc::MNT_LOCAL as u32) != 0 {
        return None;
    }
    let bytes: Vec<_> = fs
        .f_mntfromname
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8(bytes).ok()
}

#[cfg(target_os = "linux")]
fn volume_source(path: &Path) -> Option<String> {
    let real = path.canonicalize().ok()?;
    let table = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    table
        .lines()
        .filter_map(|line| {
            let mount = line.split_whitespace().nth(4)?.replace("\\040", " ");
            let mut fields = line.split_once(" - ")?.1.split_whitespace();
            let remote = match fields.next()? {
                "fuse.s3fs" | "fuse.mountpoint-s3" | "fuse.goofys" => "s3://",
                _ => fields.next()?,
            };
            real.starts_with(&mount).then_some((mount.len(), remote))
        })
        .max_by_key(|(len, _)| *len)
        .map(|(_, remote)| remote.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mounted_local_subnets_include_the_whole_prefix_but_not_tunnels() {
        let adapter = |name: &str, ip: &str, prefix| Address {
            connection: name.into(),
            address: ip.parse().unwrap(),
            prefix,
            hardware: [0; 6],
            internal: false,
            scope: 0,
        };
        let all = [
            adapter("en0", "192.168.10.2", 23),
            adapter("en0", "fd00:1::1", 64),
            adapter("utun1", "100.88.2.3", 10),
        ];
        for (ip, distant) in [
            ("192.168.11.9", false),
            ("fd00:1::88", false),
            ("::1", false),
            ("192.168.12.2", true),
            ("100.87.1.2", true),
        ] {
            assert_eq!(off_lan(ip.parse().unwrap(), &all), distant);
        }
    }
}
