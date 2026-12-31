//! A general plug-in that needs script results in its entry point.

use std::{ffi::CStr, ptr};

use after_effects_sys as ae;

/// # Safety
/// The host's pointers for the lifetime of the entry point.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    id: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> ae::A_Err {
    // SAFETY: the suite tables live until release. Script replies are
    // NUL-terminated and read only while the host's handles are locked.
    unsafe {
        let acquire = (*basic).AcquireSuite.unwrap();
        let release = (*basic).ReleaseSuite.unwrap();
        let utility = ae::kAEGPUtilitySuite.as_ptr().cast();
        let memory = ae::kAEGPMemorySuite.as_ptr().cast();
        let (mut u, mut m) = (ptr::null(), ptr::null());
        if acquire(utility, 13, &mut u) != 0 {
            return 1;
        }
        if acquire(memory, 1, &mut m) != 0 {
            release(utility, 13);
            return 1;
        }
        let run = (*u.cast::<ae::AEGP_UtilitySuite6>())
            .AEGP_ExecuteScript
            .unwrap();
        let mem = &*m.cast::<ae::AEGP_MemorySuite1>();
        let text = |handle: ae::AEGP_MemHandle, expected: &[u8]| {
            let mut p = ptr::null_mut();
            if handle.is_null() || mem.AEGP_LockMemHandle.unwrap()(handle, &mut p) != 0 {
                return false;
            }
            let matches = !p.is_null() && CStr::from_ptr(p.cast()).to_bytes() == expected;
            mem.AEGP_UnlockMemHandle.unwrap()(handle);
            mem.AEGP_FreeMemHandle.unwrap()(handle);
            matches
        };
        let mut valid = true;
        for (src, ok, err) in [
            (c"app.version", "26.2.1", ""),
            (c"throw 'error'", "", "error"),
            (c"String(6 * 7)", "42", ""),
        ] {
            let (mut result, mut error) = (ptr::null_mut(), ptr::null_mut());
            let e = run(id, src.as_ptr(), 0, &mut result, &mut error);
            valid &= (e == 0) == err.is_empty();
            valid &= text(result, ok.as_bytes());
            valid &= text(error, err.as_bytes());
        }
        release(memory, 1);
        release(utility, 13);
        i32::from(!valid)
    }
}
