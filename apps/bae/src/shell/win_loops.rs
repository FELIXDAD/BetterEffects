//! Windows runs the thread itself while a menu is open, a window is moved or sized, or
//! a dialog of the system's is up: messages come, but winit's loop stands still, and
//! what waits for a time in it is not heard of.

use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE, GUITHREADINFO,
    GetGUIThreadInfo,
};
use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};

/// Whether `window`'s thread is in such a loop now.
pub(super) fn inside(window: &winit::window::Window) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a query of this thread, with the size of what it writes to.
    let asked = unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut info) };
    let loops = GUI_INMENUMODE | GUI_INMOVESIZE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE;
    if asked.is_err() || (info.flags & loops).0 != 0 {
        return true;
    }
    // A dialog disables the window it belongs to.
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return true;
    };
    let window = windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _);
    // SAFETY: a query of a live window.
    unsafe { !IsWindowEnabled(window).as_bool() }
}
