//! An empty native workspace panel using the same table as the host.
use super::*;
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct PanelSuite1 {
    register: unsafe extern "C" fn(
        ae::AEGP_PluginID,
        *const c_char,
        Create,
        *mut c_void,
        ae::A_Boolean,
    ) -> ae::A_Err,
    unregister: unsafe extern "C" fn(*const c_char) -> ae::A_Err,
    set_title: unsafe extern "C" fn(*mut c_void, *const c_char) -> ae::A_Err,
    toggle: unsafe extern "C" fn(*const c_char) -> ae::A_Err,
    is_shown:
        unsafe extern "C" fn(*const c_char, *mut ae::A_Boolean, *mut ae::A_Boolean) -> ae::A_Err,
}

type Create = Option<
    unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut Functions,
        *mut *mut c_void,
    ) -> ae::A_Err,
>;

/// The sizes the panel likes, and its flyout menu. (Not asked for: the window has any size,
/// and no such menu.)
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Functions([usize; 3]);

const SUITE: &[u8] = b"AEGP Workspace Panel Suite\0";
const TEST: &CStr = c"BAE Test Panel";
unsafe extern "C" fn open(
    _: *mut c_void,
    _: *mut c_void,
    view: *mut c_void,
    panel: *mut c_void,
    functions: *mut Functions,
    data: *mut *mut c_void,
) -> E {
    record(
        "create panel",
        0,
        &format!("view={} panel={}", !view.is_null(), !panel.is_null()),
    );
    // SAFETY: this empty test panel supplies no optional callbacks or data.
    unsafe {
        if let Some(f) = functions.as_mut() {
            *f = Functions::default()
        }
        if let Some(p) = data.as_mut() {
            *p = null_mut()
        }
        if !panel.is_null()
            && let Some(s) = get::<PanelSuite1>(SUITE, 1)
        {
            record("title", (s.set_title)(panel, TEST.as_ptr()), "");
        }
    }
    0
}
pub(super) unsafe fn register() -> Option<()> {
    // SAFETY: the name and callback have module lifetime.
    unsafe {
        let p = get::<PanelSuite1>(SUITE, 1)?;
        record(
            "register panel",
            (p.register)(owner(), TEST.as_ptr(), Some(open), null_mut(), 0),
            "",
        );
    }
    Some(())
}
pub(super) unsafe fn toggle(change: bool) -> Option<()> {
    // SAFETY: query only our panel, without touching the native view.
    unsafe {
        let p = get::<PanelSuite1>(SUITE, 1)?;
        for after in 0..=u8::from(change) {
            if after == 1 {
                record("toggle panel", (p.toggle)(TEST.as_ptr()), "")
            }
            let (mut shown, mut front) = (0, 0);
            let e = (p.is_shown)(TEST.as_ptr(), &mut shown, &mut front);
            record(
                "panel state",
                e,
                &format!("after={after} shown={shown} front={front}"),
            );
        }
    }
    Some(())
}
