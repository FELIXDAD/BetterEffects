//! What the PF AE App suite has for plug-ins that draw windows of their own: the fonts of
//! the application's and a window with a bar for long work.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use after_effects_sys as ae;
use bae_aex_host::windows::Progress;

use super::{bad, fresh, ok};

/// The interface's font, by its PostScript name.
const FONT: &str = if cfg!(windows) {
    "SegoeUI"
} else {
    "LucidaGrande"
};

/// PF_GetFontStyleSheet: the font, size and style (1 bold, 2 italic) of a kind of text, as
/// large and as heavy as AE 26.2.1 says. Of a kind there is not: nothing, and no error.
pub(super) unsafe extern "C" fn font(
    sheet: ae::PF_FontStyleSheet,
    name: *mut ae::PF_FontName,
    number: *mut ae::A_short,
    size: *mut ae::A_short,
    style: *mut ae::A_short,
) -> ae::PF_Err {
    let (text, points, drawn) = match sheet as i32 {
        0 => (FONT, 11, 0),
        kind @ 1..=6 => (FONT, 11, (kind - 1) % 3),
        kind @ 7..=9 => (FONT, 12, kind - 7),
        _ => ("", 0, 0),
    };
    // SAFETY: the plug-in's out values, or null.
    unsafe {
        if let Some(name) = fresh(name) {
            for (to, from) in name.font_nameAC.iter_mut().zip(text.bytes().chain([0])) {
                *to = from as std::ffi::c_char;
            }
        }
        if let Some(number) = fresh(number) {
            *number = 0;
        }
        if let Some(size) = fresh(size) {
            *size = points;
        }
        if let Some(style) = fresh(style) {
            *style = drawn as ae::A_short;
        }
    }
    ok()
}

/// Opaque local handles and the corresponding serial numbers in the host.
static OPEN: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);

/// PF_CreateNewAppProgressDialog.
pub(super) unsafe extern "C" fn new_progress(
    title: *const ae::A_UTF16Char,
    cancel: *const ae::A_UTF16Char,
    endless: ae::PF_Boolean,
    out: *mut ae::PF_AppProgressDialogP,
) -> ae::PF_Err {
    // SAFETY: the plug-in's out value.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    // SAFETY: the plug-in's NUL-terminated text, or null.
    let title = unsafe { super::idle::name(title.cast(), true) }.unwrap_or_default();
    // SAFETY: as for the title.
    let cancel = unsafe { super::idle::name(cancel.cast(), true) }.unwrap_or_default();
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    let made = Box::into_raw(Box::new(0u8));
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    open.get_or_insert_default().insert(made as usize, key);
    drop(open);
    crate::general::progress(Progress::Begin(key, title, cancel, endless != 0));
    *out = made.cast();
    ok()
}

/// PF_AppProgressDialogUpdate: only an explicit cancellation interrupts the work.
pub(super) unsafe extern "C" fn update_progress(
    dialog: ae::PF_AppProgressDialogP,
    done: ae::A_long,
    total: ae::A_long,
) -> ae::PF_Err {
    let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(&key) = open.as_ref().and_then(|o| o.get(&(dialog as usize))) else {
        return bad();
    };
    drop(open);
    if crate::general::progress(Progress::Tick(key, done, total)) {
        return ae::PF_Interrupt_CANCEL as _;
    }
    ok()
}

/// PF_DisposeAppProgressDialog.
pub(super) unsafe extern "C" fn end_progress(dialog: ae::PF_AppProgressDialogP) -> ae::PF_Err {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(key) = open.as_mut().and_then(|o| o.remove(&(dialog as usize))) else {
        return bad();
    };
    drop(open);
    crate::general::progress(Progress::End(key));
    // SAFETY: made by `new_progress`, and no longer known.
    drop(unsafe { Box::from_raw(dialog.cast::<u8>()) });
    ok()
}
