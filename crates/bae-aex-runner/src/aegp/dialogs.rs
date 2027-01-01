//! What the PF AE App suite has for plug-ins that draw windows of their own: the fonts of
//! the application's and a window with a bar for long work.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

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

struct Dialog {
    key: u64,
    endless: bool,
    sent: Option<(Instant, Option<u8>)>,
    cancelled: bool,
}

static OPEN: LazyLock<Mutex<HashMap<usize, Dialog>>> = LazyLock::new(Default::default);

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
    let endless = endless != 0;
    let state = Dialog {
        key,
        endless,
        sent: None,
        cancelled: false,
    };
    OPEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(made as usize, state);
    crate::general::progress(Progress::Begin(key, title, cancel, endless));
    *out = made.cast();
    ok()
}

/// PF_AppProgressDialogUpdate: only an explicit cancellation interrupts the work.
pub(super) unsafe extern "C" fn update_progress(
    dialog: ae::PF_AppProgressDialogP,
    done: ae::A_long,
    total: ae::A_long,
) -> ae::PF_Err {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(state) = open.get_mut(&(dialog as usize)) else {
        return bad();
    };
    if state.cancelled {
        return ae::PF_Interrupt_CANCEL as _;
    }
    let percent = (!state.endless && total > 0)
        .then(|| (i64::from(done.clamp(0, total)) * 100 / i64::from(total)) as u8);
    let now = Instant::now();
    if let Some((at, previous)) = state.sent {
        let interval = if previous == percent {
            Duration::from_millis(50)
        } else {
            Duration::from_nanos(33_333_334)
        };
        if now.duration_since(at) < interval {
            return ok();
        }
    }
    let key = state.key;
    state.sent = Some((now, percent));
    drop(open);
    if crate::general::progress(Progress::Tick(key, percent)) {
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(current) = open.get_mut(&(dialog as usize)).filter(|d| d.key == key) {
            current.cancelled = true;
        }
        return ae::PF_Interrupt_CANCEL as _;
    }
    ok()
}

/// PF_DisposeAppProgressDialog.
pub(super) unsafe extern "C" fn end_progress(dialog: ae::PF_AppProgressDialogP) -> ae::PF_Err {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(state) = open.remove(&(dialog as usize)) else {
        return bad();
    };
    drop(open);
    crate::general::progress(Progress::End(state.key));
    // SAFETY: made by `new_progress`, and no longer known.
    drop(unsafe { Box::from_raw(dialog.cast::<u8>()) });
    ok()
}
