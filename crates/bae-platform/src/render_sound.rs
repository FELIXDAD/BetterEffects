//! Render queue feedback through the user's system sound scheme.

/// One sound for a completed batch, chosen by its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSound {
    Complete,
    Error,
}

impl RenderSound {
    /// Missing devices, missing events and muted schemes stay silent.
    pub fn play(self) {
        if !super::recorded(super::Launch::Sound(self)) {
            let _ = std::thread::Builder::new()
                .name("bae-render-sound".to_owned())
                .spawn(move || self.play_system());
        }
    }

    #[cfg(windows)]
    fn play_system(self) {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_NODEFAULT, SND_SYSTEM};
        use windows_sys::core::w;
        let alias = match self {
            Self::Complete => w!("Notification.Default"),
            Self::Error => w!("SystemHand"),
        };
        // SAFETY: static, terminated UTF-16 alias. Route through the system
        // sounds session and never substitute the default beep.
        unsafe {
            PlaySoundW(
                alias,
                std::ptr::null_mut(),
                SND_ALIAS | SND_SYSTEM | SND_NODEFAULT,
            )
        };
    }

    #[cfg(target_os = "macos")]
    fn play_system(self) {
        use objc2_app_kit::NSSound;
        use objc2_foundation::{NSUserDefaults, ns_string};
        objc2::rc::autoreleasepool(|_| {
            let defaults = NSUserDefaults::standardUserDefaults();
            let enabled = ns_string!("com.apple.sound.uiaudio.enabled");
            if defaults.objectForKey(enabled).is_some() && !defaults.boolForKey(enabled) {
                return;
            }
            let volume = ns_string!("com.apple.sound.beep.volume");
            let level = defaults
                .objectForKey(volume)
                .map(|_| defaults.floatForKey(volume));
            if level.is_some_and(|v| v <= 0.) {
                return;
            }
            let name = match self {
                Self::Complete => ns_string!("Glass"),
                Self::Error => ns_string!("Basso"),
            };
            if let Some(sound) = NSSound::soundNamed(name) {
                sound.setVolume(level.unwrap_or(1.).clamp(0., 1.));
                let _ = sound.play();
            }
        });
    }

    #[cfg(target_os = "linux")]
    fn play_system(self) {
        use std::process::{Command, Stdio};
        let event = match self {
            Self::Complete => "complete",
            Self::Error => "dialog-error",
        };
        // The desktop resolves the theme and respects disabled event sounds.
        let _ = Command::new("canberra-gtk-play")
            .args(["-i", event])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    fn play_system(self) {}
}
