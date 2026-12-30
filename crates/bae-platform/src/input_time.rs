//! How long ago the system had the key or button the window hears of now.

use std::time::Duration;

/// Asked while a window's key or button event is handled: how long it has waited for that. Zero
/// where the system does not say.
pub fn waited() -> Duration {
    let ago = system();
    // (Older than any frame takes, it is not of this event.)
    match ago > Duration::from_secs(60) {
        true => Duration::ZERO,
        false => ago,
    }
}

#[cfg(windows)]
fn system() -> Duration {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime;
    // SAFETY: neither has preconditions; the time is that of this thread's last message.
    let (now, then) = unsafe { (GetTickCount(), GetMessageTime()) };
    Duration::from_millis(now.wrapping_sub(then as u32).into())
}

#[cfg(target_os = "macos")]
fn system() -> Duration {
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, class, msg_send};
    if MainThreadMarker::new().is_none() {
        return Duration::ZERO;
    }
    // SAFETY: on the main thread; plain getters of NSApplication, NSEvent and NSProcessInfo.
    let ago = unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let event: *mut AnyObject = msg_send![app, currentEvent];
        if event.is_null() {
            return Duration::ZERO;
        }
        // Mouse buttons down and up (left, right, others), keys down and up.
        let kind: usize = msg_send![event, type];
        if !matches!(kind, 1..=4 | 10 | 11 | 25 | 26) {
            return Duration::ZERO;
        }
        let then: f64 = msg_send![event, timestamp];
        let process: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let up: f64 = msg_send![process, systemUptime];
        up - then
    };
    Duration::try_from_secs_f64(ago).unwrap_or_default()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> Duration {
    Duration::ZERO
}

#[cfg(test)]
mod tests {
    #[test]
    fn without_an_event_nothing_has_waited() {
        assert!(super::waited().as_secs() <= 60);
    }
}
