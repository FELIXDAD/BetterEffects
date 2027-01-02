//! Save and restore the foreground window around a plug-in dialog. An optional
//! call made without a visible host must not disturb another application's UI.
use super::{ae, none};
use desktop::Window;

struct Saved {
    id: u64,
    previous: Option<Window>,
    activated: Option<Window>,
}

thread_local! {
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static SAVED: std::cell::RefCell<Vec<Saved>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn no_host(name: &'static str) -> ae::PF_Err {
    crate::gaps::once(crate::gaps::Key::Text(name.into()), || {
        format!("{name}: no visible host")
    });
    none()
}

pub(super) unsafe extern "C" fn save_background() -> ae::PF_Err {
    // A hidden editor can be nested inside a visible one. Its matching restore
    // must not take the outer owner's slot, even if the desktop changes.
    let visible = desktop::host().is_some();
    let previous = if visible { desktop::current() } else { None };
    let result = SAVED.with_borrow_mut(|stack| {
        if stack.len() == 32 {
            return crate::gaps::refused(ae::PF_Err_BAD_CALLBACK_PARAM as ae::PF_Err);
        }
        let id = NEXT.get().wrapping_add(1);
        NEXT.set(id);
        stack.push(Saved {
            id,
            previous,
            activated: None,
        });
        none()
    });
    if result == none() && !visible {
        return no_host("PF_SaveBackgroundState");
    }
    result
}

fn owner() -> Option<u64> {
    SAVED.with_borrow(|stack| stack.last().map(|saved| saved.id))
}

fn activated(id: Option<u64>, host: Window) {
    if let Some(id) = id {
        SAVED.with_borrow_mut(|stack| {
            if let Some(saved) = stack.iter_mut().rev().find(|saved| saved.id == id) {
                saved.activated = Some(host);
            }
        });
    }
}

pub(super) unsafe extern "C" fn foreground() -> ae::PF_Err {
    let Some(host) = desktop::host() else {
        return no_host("PF_ForceForeground");
    };
    if desktop::current().as_ref() == Some(&host) {
        return none();
    }
    // Activating a window can call into a plug-in. Never borrow the stack
    // across a call to the window system.
    let saved = owner();
    if desktop::activate(&host) {
        activated(saved, host);
    } else {
        crate::gaps::once(crate::gaps::Key::Text("foreground denied".into()), || {
            "PF_ForceForeground: activation declined by the desktop".to_owned()
        });
    }
    none()
}

pub(super) unsafe extern "C" fn restore_background() -> ae::PF_Err {
    let Some(saved) = SAVED.with_borrow_mut(Vec::pop) else {
        return if desktop::host().is_none() {
            no_host("PF_RestoreBackgroundState")
        } else {
            none()
        };
    };
    // Do not undo a user's switch to another application.
    if let (Some(previous), Some(activated)) = (saved.previous, saved.activated)
        && desktop::current() == Some(activated)
    {
        desktop::activate(&previous);
    }
    none()
}

#[cfg(windows)]
mod desktop {
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging as ui};

    #[derive(PartialEq)]
    pub(super) struct Window(HWND, u32, u32);

    fn visible(hwnd: HWND) -> Option<Window> {
        // SAFETY: user32 validates handles, even if a window was just closed.
        unsafe {
            if hwnd.is_null() || ui::IsWindowVisible(hwnd) == 0 {
                return None;
            }
            let mut pid = 0;
            let tid = ui::GetWindowThreadProcessId(hwnd, &mut pid);
            (tid != 0).then_some(Window(hwnd, pid, tid))
        }
    }

    pub(super) fn host() -> Option<Window> {
        visible(crate::host::dialog::owner()?)
    }

    pub(super) fn current() -> Option<Window> {
        // SAFETY: no parameters or ownership transfer.
        visible(unsafe { ui::GetForegroundWindow() })
    }

    pub(super) fn activate(w: &Window) -> bool {
        // SAFETY: validate again, including thread and PID in case the HWND was reused.
        visible(w.0).as_ref() == Some(w) && unsafe { ui::SetForegroundWindow(w.0) != 0 }
    }
}

#[cfg(target_os = "macos")]
mod desktop {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject, sel};

    pub(super) struct Window(Retained<AnyObject>);

    impl PartialEq for Window {
        fn eq(&self, other: &Self) -> bool {
            // SAFETY: two NSRunningApplication instances.
            unsafe { msg_send![&*self.0, isEqual: &*other.0] }
        }
    }

    pub(super) fn host() -> Option<Window> {
        let pid = *crate::host::dialog::HOST_APP.get()?;
        // SAFETY: NSRunningApplication returns nil if the host is gone.
        unsafe {
            if pid <= 1 || pid != libc::getppid() {
                return None;
            }
            let app: Option<Retained<AnyObject>> = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
            app.map(Window)
        }
    }

    pub(super) fn current() -> Option<Window> {
        // SAFETY: AppKit getters with retained results, no Cocoa pointers cross IPC.
        unsafe {
            let ws: Option<Retained<AnyObject>> = msg_send![class!(NSWorkspace), sharedWorkspace];
            let app: Option<Retained<AnyObject>> = msg_send![&*ws?, frontmostApplication];
            app.map(Window)
        }
    }

    pub(super) fn activate(w: &Window) -> bool {
        // SAFETY: same hand-off as a resident plug-in returning to BAE.
        unsafe {
            let app = &*w.0;
            let closed: bool = msg_send![app, isTerminated];
            if closed {
                return false;
            }
            let from = sel!(activateFromApplication:options:);
            let gives: bool = msg_send![app, respondsToSelector: from];
            if gives {
                let own: *mut AnyObject =
                    msg_send![class!(NSRunningApplication), currentApplication];
                msg_send![app, activateFromApplication: own, options: 0usize]
            } else {
                msg_send![app, activateWithOptions: 0usize]
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod desktop {
    pub(super) type Window = ();
    pub(super) fn host() -> Option<Window> {
        None
    }
    pub(super) fn current() -> Option<Window> {
        None
    }
    pub(super) fn activate(_: &Window) -> bool {
        false
    }
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
#[test]
fn a_hidden_or_reentrant_editor_cannot_take_the_outer_focus_slot() {
    // SAFETY: this desktop has no native windows and each call takes no arguments.
    unsafe {
        assert_eq!(save_background(), none());
        let outer = owner();
        assert!(outer.is_some());
        assert_eq!(save_background(), none());
        let inner = owner();
        assert_ne!(outer, inner);
        activated(outer, ());
        assert_eq!(restore_background(), none());
        assert_eq!(owner(), outer);
        assert!(SAVED.with_borrow(|stack| stack[0].activated.is_some()));
        assert_eq!(restore_background(), none());
        assert!(owner().is_none());
        assert_eq!(save_background(), none());
        activated(outer, ());
        assert!(SAVED.with_borrow(|stack| stack[0].activated.is_none()));
        assert_eq!(restore_background(), none());
    }
}
