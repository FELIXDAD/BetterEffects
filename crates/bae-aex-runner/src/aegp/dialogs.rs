//! What the PF AE App suite has for plug-ins that draw windows of their own: the fonts of
//! the application's and a window with a bar for long work.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use after_effects_sys as ae;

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

/// Without a progress window there is no way to cancel, so never issue a handle.
pub(super) unsafe extern "C" fn new_progress(
    _: *const ae::A_UTF16Char,
    _: *const ae::A_UTF16Char,
    _: ae::PF_Boolean,
    out: *mut ae::PF_AppProgressDialogP,
) -> ae::PF_Err {
    // SAFETY: the plug-in's out handle. Clear it even if the caller ignores the error.
    if unsafe { fresh(out) }.is_none() {
        return bad();
    }
    crate::gaps::unavailable("PF_CreateNewAppProgressDialog")
}

pub(super) unsafe extern "C" fn update_progress(
    _: ae::PF_AppProgressDialogP,
    _: ae::A_long,
    _: ae::A_long,
) -> ae::PF_Err {
    crate::gaps::unavailable("PF_AppProgressDialogUpdate")
}

pub(super) unsafe extern "C" fn end_progress(_: ae::PF_AppProgressDialogP) -> ae::PF_Err {
    crate::gaps::unavailable("PF_DisposeAppProgressDialog")
}
