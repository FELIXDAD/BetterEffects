//! A BAE test effect. Ask for window operations through the host's public suites,
//! report every answer, then keep working after cleanup.

use std::ffi::{c_char, c_void};
use std::ptr;

use after_effects_sys as ae;

/// # Safety
/// Called by an AE host with its registration callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    to: ae::PF_PluginDataPtr,
    register: ae::PF_PluginDataCB2,
    _: *mut ae::SPBasicSuite,
    _: *const c_char,
    _: *const c_char,
) -> ae::PF_Err {
    // SAFETY: the host's callback and static strings.
    unsafe {
        register.unwrap()(
            to,
            c"Window Answers".as_ptr().cast(),
            c"BAE Window Answers".as_ptr().cast(),
            c"BAE".as_ptr().cast(),
            c"EffectMain".as_ptr().cast(),
            i32::from_be_bytes(*b"eFKT"),
            13,
            28,
            0,
            c"".as_ptr().cast(),
        )
    }
}

/// # Safety
/// The host's basic suite, and the struct of this version.
unsafe fn with<T>(basic: &ae::SPBasicSuite, name: &[u8], version: i32, ask: impl FnOnce(&T)) {
    let name = name.as_ptr().cast();
    let mut table = ptr::null();
    // SAFETY: the host supplies the table until released.
    unsafe {
        if basic.AcquireSuite.unwrap()(name, version, &mut table) == 0 {
            ask(&*table.cast());
            basic.ReleaseSuite.unwrap()(name, version);
        }
    }
}

macro_rules! ask {
    ($s:ident, $f:ident($($arg:expr),*)) => {
        eprintln!("answer {} {}", stringify!($f), $s.$f.unwrap()($($arg),*))
    };
}

unsafe fn windows(basic: &ae::SPBasicSuite) {
    // SAFETY: each table at its published version. All out values are locals.
    unsafe {
        with(
            basic,
            ae::kAEGPUtilitySuite,
            13,
            |s: &ae::AEGP_UtilitySuite6| {
                ask!(s, AEGP_ShowHideAllFloaters(0));
                ask!(s, AEGP_ShowHideAllFloaters(0));
            },
        );
        macro_rules! background {
            ($s:ident) => {{
                ask!($s, PF_SaveBackgroundState());
                ask!($s, PF_ForceForeground());
                ask!($s, PF_RestoreBackgroundState());
                ask!($s, PF_RefreshAllWindows());
            }};
        }
        with(basic, ae::kPFAdvAppSuite, 1, |s: &ae::PF_AdvAppSuite1| {
            background!(s)
        });
        with(basic, ae::kPFAdvAppSuite, 2, |s: &ae::PF_AdvAppSuite2| {
            background!(s)
        });
        with(basic, ae::kPFAppSuite, 1, |s: &ae::PFAppSuite6| {
            let title = [87u16, 0];
            for endless in [0, 1] {
                let mut dialog = ptr::dangling_mut();
                ask!(
                    s,
                    PF_CreateNewAppProgressDialog(
                        title.as_ptr(),
                        ptr::null(),
                        endless,
                        &mut dialog
                    )
                );
                eprintln!("empty handle {}", dialog.is_null());
                ask!(s, PF_AppProgressDialogUpdate(dialog, 1, 2));
                ask!(s, PF_DisposeAppProgressDialog(dialog));
            }
            let mut size = 0;
            ask!(
                s,
                PF_GetFontStyleSheet(
                    1,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut size,
                    ptr::null_mut()
                )
            );
            eprintln!("font size {size}");
        });
    }
}

// The integration test draws 16 x 4. In the interactive check the window
// stays up for a real click. A second dialog must not inherit cancellation.
unsafe fn analysis(i: &ae::PF_InData) -> ae::PF_Err {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    static FIRST: AtomicBool = AtomicBool::new(true);
    if !FIRST.swap(false, Ordering::Relaxed) {
        return 0;
    }
    let mut result = 1;
    // SAFETY: the UTF-16 title and local handle stay live for every call.
    unsafe {
        with(
            &*i.pica_basicP,
            ae::kPFAppSuite,
            1,
            |s: &ae::PFAppSuite6| {
                let title: Vec<u16> = "Analysis".encode_utf16().chain([0]).collect();
                let mut handle = ptr::null_mut();
                for first in [true, false] {
                    if s.PF_CreateNewAppProgressDialog.unwrap()(
                        title.as_ptr(),
                        ptr::null(),
                        0,
                        &mut handle,
                    ) != 0
                    {
                        return;
                    }
                    let start = Instant::now();
                    let answer = loop {
                        let code = s.PF_AppProgressDialogUpdate.unwrap()(handle, 1, 2);
                        if !first || code != 0 || start.elapsed() > Duration::from_secs(12) {
                            break code;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    };
                    let expected = if first {
                        ae::PF_Interrupt_CANCEL as ae::PF_Err
                    } else {
                        0
                    };
                    if s.PF_DisposeAppProgressDialog.unwrap()(handle) != 0 || answer != expected {
                        return;
                    }
                }
                eprintln!("analysis cancelled, disposed, restarted");
                result = 0;
            },
        );
    }
    result
}

/// # Safety
/// The host's pointers for the duration of their command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: the host's suites and two worlds for this command.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            (*out).my_version = 1 << 19;
            windows(&*(*input).pica_basicP);
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            (*out).num_params = 1;
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            if ((i.width, i.height) == (16, 4) || std::env::var_os("BAE_TEST_PROGRESS").is_some())
                && analysis(i) != 0
            {
                return 1;
            }
            let none = ptr::null_mut();
            return (*i.utils).copy.unwrap()(
                i.effect_ref,
                &mut (**params).u.ld,
                output,
                none,
                none,
            );
        }
    }
    0
}
