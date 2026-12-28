//! Windows: a message loop. AE's functions give the plug-in BAE's main window; a window of
//! its own that is active in this process, while BAE's is in front, would be the one in front
//! in AE. Only the program in front may put another there, so BAE is asked to.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use bae_aex_host::ipc::Reply;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetActiveWindow, GetAsyncKeyState, GetKeyboardState, IsWindowEnabled, SetKeyboardState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumThreadWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow,
    GetMessageW, GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetForegroundWindow, SetTimer, TranslateMessage, WM_NULL, WS_EX_NOACTIVATE,
};

use super::{EVERY, NEW, Next, OVER, bae_in_front, finish, tick};
use crate::general;
use crate::host::dialog;

static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
/// The timer runs.
static TICKS: AtomicBool = AtomicBool::new(false);
/// A window of the plug-in's was in front.
static TOOK: AtomicBool = AtomicBool::new(false);
/// Whether we mirrored async key states into this thread's input table.
static SYNCED_KEYS: AtomicBool = AtomicBool::new(false);

/// Copies live hardware key down/up states into this thread's `GetKeyState` table so resident
/// plug-ins that poll `GetKeyState` (such as Video Copilot FX Console) detect shortcuts while
/// BAE's window has keyboard focus in another process.
fn sync_keys_from_async() {
    let mut state = [0u8; 256];
    // SAFETY: 256-byte buffer required by GetKeyboardState / SetKeyboardState.
    unsafe {
        if GetKeyboardState(state.as_mut_ptr()) == 0 {
            return;
        }
        for (vk, slot) in state.iter_mut().enumerate().skip(1).take(254) {
            if GetAsyncKeyState(vk as i32) < 0 {
                *slot |= 0x80;
            } else {
                *slot &= 0x7F;
            }
        }
        SetKeyboardState(state.as_ptr());
    }
}

/// Runs right before idle hooks while BAE or this plug-in is in front.
pub(super) fn before_hooks() {
    if bae_in_front() && !in_front() {
        sync_keys_from_async();
        SYNCED_KEYS.store(true, Ordering::Relaxed);
    } else if SYNCED_KEYS.swap(false, Ordering::Relaxed) {
        // Refresh once after focus moves to the plug-in's own window so modifier keys
        // released during the handoff (e.g. Shift / Space) do not stay latched.
        sync_keys_from_async();
    }
}

pub(super) fn begin(owner: usize) {
    dialog::OWNER.store(owner, Ordering::Relaxed);
    let mut message = MSG::default();
    // SAFETY: looks for a message, which makes the thread's queue: what others post it from
    // now on is there.
    unsafe {
        PeekMessageW(
            &mut message,
            std::ptr::null_mut(),
            WM_NULL,
            WM_NULL,
            PM_NOREMOVE,
        );
        MAIN_THREAD.store(GetCurrentThreadId(), Ordering::Release);
    }
}

/// The loop looks at what is new. From any thread.
pub(super) fn wake() {
    let thread = MAIN_THREAD.load(Ordering::Acquire);
    // SAFETY: a message without data to the thread of the loop.
    unsafe { PostThreadMessageW(thread, WM_NULL, 0, 0) };
}

fn is_own(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: any window, and an out value.
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        process == GetCurrentProcessId()
    }
}

/// Whether BAE's main window (or an owned window of it) is currently the foreground window.
pub(super) fn owner_in_front() -> bool {
    let Some(owner) = dialog::owner() else {
        return false;
    };
    let owner = owner.cast();
    // SAFETY: queries current foreground HWND and its owner.
    unsafe {
        let front = GetForegroundWindow();
        !front.is_null() && (front == owner || GetWindow(front, GW_OWNER) == owner)
    }
}

/// Whether a window of this process is the one in front.
pub(super) fn in_front() -> bool {
    // SAFETY: gives a window or null.
    let front = unsafe { GetForegroundWindow() };
    !front.is_null() && is_own(front)
}

/// Whether `window` is a system/IME helper window rather than the plug-in's own UI.
fn is_ime_or_helper(window: HWND) -> bool {
    let mut class = [0u16; 64];
    // SAFETY: fixed buffer of 64 UTF-16 code units.
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    if len <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&class[..len as usize]);
    matches!(
        name.as_str(),
        "IME" | "MSCTFIME UI" | "CicMarshalWndClass" | "GDI+ Hook Window Class"
    ) || name.starts_with("SoPY_")
        || name.starts_with("Sogou_")
}

/// A visible, activatable window of this thread, if any.
fn visible_window() -> Option<HWND> {
    unsafe extern "system" fn seen(window: HWND, found: LPARAM) -> i32 {
        // SAFETY: a window of this thread, and `found` below.
        unsafe {
            if IsWindowVisible(window) != 0 && IsWindowEnabled(window) != 0 {
                let ex = GetWindowLongW(window, GWL_EXSTYLE) as u32;
                if ex & WS_EX_NOACTIVATE == 0 && !is_ime_or_helper(window) {
                    let mut rect = RECT::default();
                    if GetWindowRect(window, &mut rect) != 0
                        && rect.right > rect.left
                        && rect.bottom > rect.top
                    {
                        *(found as *mut HWND) = window;
                        return 0;
                    }
                }
            }
        }
        1
    }
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback writes to `found` before this returns.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(seen), &raw mut found as LPARAM) };
    (!found.is_null()).then_some(found)
}

/// Whether the plug-in has a window that is seen.
fn has_window() -> bool {
    visible_window().is_some()
}

/// The plug-in's window comes to the front, and BAE's once it is gone.
pub(super) fn hand_over() {
    if in_front() {
        TOOK.store(true, Ordering::Relaxed);
        if !has_window() {
            back();
        }
        return;
    }
    // SAFETY: gives a window of this thread or null.
    let active = unsafe { GetActiveWindow() };
    // SAFETY: as above.
    let target = if !active.is_null()
        && is_own(active)
        && unsafe { IsWindowVisible(active) } != 0
        && !is_ime_or_helper(active)
    {
        Some(active)
    } else {
        visible_window()
    };
    if let Some(window) = target
        && bae_in_front()
    {
        general::turn().say(&Reply::InFront(window as usize));
        return;
    }
    // (With its window gone nobody is in front, unless the user went elsewhere.)
    // SAFETY: gives a window or null.
    if TOOK.swap(false, Ordering::Relaxed) && unsafe { GetForegroundWindow() }.is_null() {
        back();
    }
}

/// BAE's window is in front again.
fn back() {
    TOOK.store(false, Ordering::Relaxed);
    if let Some(bae) = dialog::owner() {
        // SAFETY: BAE's window; what this process may do while it was in front last.
        unsafe { SetForegroundWindow(bae.cast()) };
    }
}

unsafe extern "system" fn fires(_: HWND, _: u32, timer: usize, _: u32) {
    if tick() == Next::Rest {
        // SAFETY: the timer that fires.
        unsafe { KillTimer(std::ptr::null_mut(), timer) };
        TICKS.store(false, Ordering::Relaxed);
        // (What BAE said since `tick` looked would wait else.)
        if NEW.load(Ordering::Relaxed) {
            wake();
        }
    }
}

pub(super) fn run() {
    let mut message = MSG::default();
    loop {
        if !TICKS.swap(true, Ordering::Relaxed) {
            // SAFETY: a timer of this thread's; `fires` has its signature.
            unsafe {
                SetTimer(
                    std::ptr::null_mut(),
                    0,
                    EVERY.as_millis() as u32,
                    Some(fires),
                )
            };
        }
        // SAFETY: the thread's messages, to the windows they are for. (WM_QUIT is for AE's
        // end: BAE's is what counts.)
        unsafe {
            GetMessageW(&mut message, std::ptr::null_mut(), 0, 0);
            if OVER.load(Ordering::Relaxed) {
                finish();
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
