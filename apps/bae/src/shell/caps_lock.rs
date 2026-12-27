//! Caps Lock from the system (egui and winit do not report it), for
//! [`bae_ui::keylocks::KeyLocks`].

#[cfg(target_os = "macos")]
pub(super) fn on() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // kCGEventSourceStateCombinedSessionState, kCGEventFlagMaskAlphaShift.
    // SAFETY: a pure query of the modifier state; no pointers involved.
    unsafe { CGEventSourceFlagsState(0) & (1 << 16) != 0 }
}

#[cfg(windows)]
pub(super) fn on() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
    // SAFETY: a pure query of the key's toggle state; no pointers involved.
    unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
}

#[cfg(target_os = "linux")]
pub(super) fn on() -> bool {
    // Kernel keyboard LED sysfs node works on both X11 and Wayland with no
    // display-server FFI. Returns false in headless/container environments.
    let Ok(entries) = std::fs::read_dir("/sys/class/leds") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.ends_with("::capslock")
            && let Ok(text) = std::fs::read_to_string(entry.path().join("brightness"))
            && text.trim() != "0"
        {
            return true;
        }
    }
    false
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub(super) fn on() -> bool {
    false
}
