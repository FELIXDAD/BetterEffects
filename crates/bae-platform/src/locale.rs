//! The language the user has the system in.

/// The first of the user's preferred languages (macOS: System Settings >
/// Language & Region), e.g. `zh-Hans-CN`.
#[cfg(target_os = "macos")]
pub fn preferred() -> Option<String> {
    let languages = objc2_foundation::NSLocale::preferredLanguages();
    languages.firstObject().map(|l| l.to_string())
}

/// The user's locale name (Windows: Settings > Time & language), e.g. `zh-CN`.
#[cfg(windows)]
pub fn preferred() -> Option<String> {
    let mut name = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH (85) UTF-16 units.
    let n = unsafe {
        windows_sys::Win32::Globalization::GetUserDefaultLocaleName(
            name.as_mut_ptr(),
            name.len() as i32,
        )
    };
    (n > 1).then(|| String::from_utf16_lossy(&name[..n as usize - 1]))
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn preferred() -> Option<String> {
    None
}
