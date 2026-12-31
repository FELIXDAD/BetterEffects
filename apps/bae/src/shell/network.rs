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
    (String::new(), false)
}

pub fn current() -> (String, bool) {
    let (name, metered) = cost();
    let mut connections: Vec<_> = bae_platform::system::addresses()
        .into_iter()
        .filter(|a| !a.internal)
        .map(|a| format!("{}:{}", a.connection, a.address))
        .collect();
    connections.sort_unstable();
    let identity = format!("{name}\0{}\0{metered}", connections.join("\0"));
    (bae_model::asset::mounted::key(identity.as_bytes()), metered)
}
