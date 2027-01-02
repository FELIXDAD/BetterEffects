//! The After Effects that is open on this computer, and having it run a script of BAE's. Nothing is
//! installed in it for that. On Windows it takes a script on its command line and hands it to the
//! one that is open; on macOS a script is an Apple event, and the system asks the user once whether
//! BAE may control After Effects.

use std::process::Child;

/// An After Effects that is open.
pub struct AfterEffects(imp::Open);

/// Why it cannot do anything for BAE now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It has a dialog open.
    Dialog,
    /// It does not answer the system: it is working.
    Busy,
    /// More than one is open, and the system does not say which is meant.
    Several,
    /// macOS: the user did not allow it.
    NotAllowed,
    Failed,
}

impl AfterEffects {
    /// The one that was in front last.
    pub fn open() -> Option<Self> {
        imp::open().into_iter().next().map(AfterEffects)
    }

    pub fn are_several() -> bool {
        imp::open().len() > 1
    }

    /// The one that copied what is on the clipboard, or the only one.
    pub fn that_copied() -> Result<Option<Self>, Refused> {
        Ok(imp::that_copied()?.map(AfterEffects))
    }

    /// Its version: 26.
    pub fn version(&self) -> Option<u32> {
        self.0.version()
    }

    /// Has it be the one of its version that gets the next script, where several are open.
    pub fn before_the_others(&self) -> Result<(), Refused> {
        self.0.before_the_others()
    }

    /// Whether it could run a script now.
    pub fn is_ready(&self) -> Result<(), Refused> {
        self.0.is_ready()
    }

    /// Has it run `script`, one line without `"` and `\`. Does not wait for it. `behind`: it stays
    /// behind BAE's window, while the answer to this is there; Windows' comes to the front with
    /// each script otherwise.
    pub fn run(&self, script: &str, behind: bool) -> std::io::Result<Asked> {
        debug_assert!(!script.contains(['"', '\\', '\n']), "{script}");
        let front = behind.then(imp::Front::keep);
        let child = self.0.command(script).spawn()?;
        Ok(Asked {
            child,
            _front: front,
        })
    }

    /// Brings its window to the front.
    pub fn show(&self) {
        self.0.show();
    }
}

/// A script on its way to After Effects.
pub struct Asked {
    child: Child,
    _front: Option<imp::Front>,
}

impl Asked {
    /// Why it did not get there, where that is known. (On Windows it is not.)
    pub fn refused(&mut self) -> Option<Refused> {
        let ended = self.child.try_wait().ok().flatten()?;
        if cfg!(windows) || ended.success() {
            return None;
        }
        let mut said = String::new();
        if let Some(errors) = &mut self.child.stderr {
            use std::io::Read as _;
            let _ = errors.read_to_string(&mut said);
        }
        tracing::warn!("After Effects did not get a script: {said}");
        // (`errAEEventNotPermitted`, and `errAEEventWouldRequireUserConsent`.)
        match said.contains("-1743") || said.contains("-1744") {
            true => Some(Refused::NotAllowed),
            false => Some(Refused::Failed),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::DataExchange::GetClipboardOwner;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW,
        GetWindowThreadProcessId, IsHungAppWindow, IsIconic, LSFW_LOCK, LSFW_UNLOCK,
        LockSetForegroundWindow, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, WS_DISABLED,
    };
    use windows_sys::core::BOOL;

    use super::Refused;

    /// While this is there no program brings its window in front of BAE's, if that is in front now.
    /// (The user still can.)
    pub struct Front;

    impl Front {
        pub fn keep() -> Self {
            // SAFETY: takes a number only; does nothing where another program is in front.
            unsafe { LockSetForegroundWindow(LSFW_LOCK) };
            Front
        }
    }

    impl Drop for Front {
        fn drop(&mut self) {
            // SAFETY: as above.
            unsafe { LockSetForegroundWindow(LSFW_UNLOCK) };
        }
    }

    /// What the class of its main window begins with; the version follows: `26.0`.
    const CLASS: &str = "AE_CApplication_";

    /// How long a window may take to come before another; one that is working does not at all.
    const TAKES_ITS_PLACE: Duration = Duration::from_millis(500);

    pub struct Open {
        window: HWND,
        process: u32,
        version: Option<u32>,
        program: PathBuf,
    }

    /// Those that are open, the one that was in front last first.
    pub fn open() -> Vec<Open> {
        unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
            // SAFETY: `open` gives the vector's address, and it lives as long as EnumWindows runs.
            let found = unsafe { &mut *(found as *mut Vec<(HWND, String)>) };
            let mut class = [0_u16; 128];
            // SAFETY: writes at most the length given.
            let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), 128) };
            let class = String::from_utf16_lossy(&class[..usize::try_from(n).unwrap_or(0)]);
            if let Some(version) = class.strip_prefix(CLASS) {
                found.push((window, version.to_owned()));
            }
            1
        }
        let mut found: Vec<(HWND, String)> = Vec::new();
        // SAFETY: `each` is called only until this returns.
        unsafe { EnumWindows(Some(each), &raw mut found as LPARAM) };
        found
            .into_iter()
            .filter_map(|(window, version)| {
                let process = process_of(window);
                Some(Open {
                    window,
                    process,
                    version: version.split('.').next()?.parse().ok(),
                    program: program(process)?,
                })
            })
            .collect()
    }

    fn process_of(window: HWND) -> u32 {
        let mut process = 0;
        // SAFETY: only reads; no window, no process.
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        process
    }

    fn program(process: u32) -> Option<PathBuf> {
        // SAFETY: the handle is this function's and closed in it; writes at most `length`.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if handle.is_null() {
                return None;
            }
            let (mut name, mut length) = (vec![0_u16; 1024], 1024);
            let read = QueryFullProcessImageNameW(handle, 0, name.as_mut_ptr(), &mut length);
            CloseHandle(handle);
            (read != 0).then(|| String::from_utf16_lossy(&name[..length as usize]).into())
        }
    }

    pub fn that_copied() -> Result<Option<Open>, Refused> {
        // SAFETY: only reads; null where no window owns the clipboard.
        let owner = process_of(unsafe { GetClipboardOwner() });
        let mut open = open();
        match open.iter().position(|ae| ae.process == owner) {
            Some(at) => Ok(Some(open.swap_remove(at))),
            None if open.len() > 1 => Err(Refused::Several),
            None => Ok(open.pop()),
        }
    }

    impl Open {
        pub fn version(&self) -> Option<u32> {
            self.version
        }

        pub fn is_ready(&self) -> Result<(), Refused> {
            // SAFETY: both only read; the window may be gone, then neither says anything.
            let (hung, style) = unsafe {
                (
                    IsHungAppWindow(self.window) != 0,
                    GetWindowLongW(self.window, GWL_STYLE),
                )
            };
            // (A dialog takes the main window's input away.)
            if style.cast_unsigned() & WS_DISABLED != 0 {
                return Err(Refused::Dialog);
            }
            if hung { Err(Refused::Busy) } else { Ok(()) }
        }

        /// Where two of one version are open, the script goes to the one whose window is above the
        /// other's (AE 26.0): this one's is put right behind the window in front.
        pub fn before_the_others(&self) -> Result<(), Refused> {
            let is_first = || open().first().is_none_or(|ae| ae.process == self.process);
            if is_first() {
                return Ok(());
            }
            // (Asked of its own thread, which may be working: BAE does not wait in there.)
            let how = SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            // SAFETY: a window that is gone is not moved; both are only named.
            unsafe { SetWindowPos(self.window, GetForegroundWindow(), 0, 0, 0, 0, how) };
            let since = Instant::now();
            while !is_first() {
                if since.elapsed() > TAKES_ITS_PLACE {
                    return Err(Refused::Busy);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }

        pub fn command(&self, script: &str) -> Command {
            let mut command = Command::new(&self.program);
            // `-so`: also while a script of the user's Startup folder runs, where `-s` says so in
            // a box that waits for somebody.
            command.args(["-so", script]);
            crate::process::without_console(&mut command);
            command
        }

        pub fn show(&self) {
            // SAFETY: a window of another program may be gone; then neither does anything.
            unsafe {
                if IsIconic(self.window) != 0 {
                    ShowWindow(self.window, SW_RESTORE);
                }
                SetForegroundWindow(self.window);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::{Command, Stdio};

    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::ns_string;

    use super::Refused;

    pub struct Open {
        /// `/Applications/Adobe After Effects 2026/Adobe After Effects 2026.app`
        app: String,
    }

    /// (An Apple event brings nothing to the front.)
    pub struct Front;

    impl Front {
        pub fn keep() -> Self {
            Front
        }
    }

    /// Those that are open, the one in front first.
    pub fn open() -> Vec<Open> {
        autoreleasepool(|_| {
            let id = ns_string!("com.adobe.AfterEffects.application");
            let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(id);
            let mut open: Vec<_> = running.iter().collect();
            open.sort_by_key(|app| !app.isActive());
            let path = |app: &NSRunningApplication| Some(app.bundleURL()?.path()?.to_string());
            let open = open.iter().filter_map(|app| path(app));
            open.map(|app| Open { app }).collect()
        })
    }

    pub fn that_copied() -> Result<Option<Open>, Refused> {
        // (macOS does not say who; `is_ready` refuses where there are others.)
        Ok(open().into_iter().next())
    }

    /// `Adobe After Effects 2026.app`: 26.
    fn version_of(app: &str) -> Option<u32> {
        let name = std::path::Path::new(app).file_stem()?.to_str()?;
        let year: u32 = name.rsplit(' ').next()?.parse().ok()?;
        year.checked_sub(2000)
    }

    impl Open {
        pub fn version(&self) -> Option<u32> {
            version_of(&self.app)
        }

        pub fn is_ready(&self) -> Result<(), Refused> {
            match open().len() {
                0 | 1 => Ok(()),
                _ => Err(Refused::Several),
            }
        }

        /// (`is_ready` refuses where there are others.)
        pub fn before_the_others(&self) -> Result<(), Refused> {
            Ok(())
        }

        pub fn command(&self, script: &str) -> Command {
            let mut command = Command::new("/usr/bin/osascript");
            let app = self.app.replace('\\', "\\\\").replace('"', "\\\"");
            for line in [
                "with timeout of 600 seconds",
                &format!("tell application \"{app}\" to DoScript \"{script}\""),
                "end timeout",
            ] {
                command.args(["-e", line]);
            }
            command.stdout(Stdio::null()).stderr(Stdio::piped());
            command
        }

        pub fn show(&self) {
            // (`open` brings an app that is open to the front.)
            let shown = Command::new("/usr/bin/open")
                .arg("-a")
                .arg(&self.app)
                .status();
            if let Err(error) = shown {
                tracing::debug!("After Effects stays behind: {error}");
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_version_is_in_the_name() {
            let of = |name: &str| super::version_of(&format!("/Applications/{name}"));
            assert_eq!(of("Adobe After Effects 2026.app"), Some(26));
            assert_eq!(of("Adobe After Effects (Beta).app"), None);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub enum Open {}
    pub struct Front;

    impl Front {
        pub fn keep() -> Self {
            Front
        }
    }

    pub fn open() -> Vec<Open> {
        Vec::new()
    }

    pub fn that_copied() -> Result<Option<Open>, super::Refused> {
        Ok(None)
    }

    impl Open {
        pub fn version(&self) -> Option<u32> {
            match *self {}
        }
        pub fn is_ready(&self) -> Result<(), super::Refused> {
            match *self {}
        }
        pub fn before_the_others(&self) -> Result<(), super::Refused> {
            match *self {}
        }
        pub fn command(&self, _: &str) -> std::process::Command {
            match *self {}
        }
        pub fn show(&self) {
            match *self {}
        }
    }
}
