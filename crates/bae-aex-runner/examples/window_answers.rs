//! A BAE test effect. Ask for window operations through the host's public suites,
//! report every answer, then keep working after cleanup.

use std::ffi::c_void;
use std::ptr;

use after_effects_sys as ae;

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
        with(basic, ae::kPFHelperSuite2, 2, |s: &ae::PF_HelperSuite2| {
            ask!(s, PF_ParseClipboard());
            ask!(s, PF_ParseClipboard());
        });
        with(basic, ae::kPFAdvItemSuite, 1, |s: &ae::PF_AdvItemSuite1| {
            ask!(s, PF_TouchActiveItem());
            ask!(s, PF_TouchActiveItem());
        });
        macro_rules! background {
            ($s:ident) => {{
                ask!($s, PF_SaveBackgroundState());
                ask!($s, PF_ForceForeground());
                ask!($s, PF_RestoreBackgroundState());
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
            let (name, button) = (title.as_ptr(), ptr::null());
            for endless in [0, 1] {
                let mut dialog = ptr::dangling_mut();
                ask!(
                    s,
                    PF_CreateNewAppProgressDialog(name, button, endless, &mut dialog)
                );
                eprintln!("empty handle {}", dialog.is_null());
                ask!(s, PF_AppProgressDialogUpdate(dialog, 1, 2));
                ask!(s, PF_DisposeAppProgressDialog(dialog));
            }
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
                let create = s.PF_CreateNewAppProgressDialog.unwrap();
                for expected in [ae::PF_Interrupt_CANCEL as ae::PF_Err, 0] {
                    if create(title.as_ptr(), ptr::null(), 0, &mut handle) != 0 {
                        return;
                    }
                    let start = Instant::now();
                    let answer = loop {
                        let code = s.PF_AppProgressDialogUpdate.unwrap()(handle, 1, 2);
                        if expected == 0 || code != 0 || start.elapsed() > Duration::from_secs(12) {
                            break code;
                        }
                        std::thread::sleep(Duration::from_millis(5));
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
        } else if cmd as i64 == ae::PF_Cmd_SEQUENCE_SETUP as i64 && (*input).width == 48 {
            let mut err = 515;
            with(
                &*(*input).pica_basicP,
                ae::kPFAdvItemSuite,
                1,
                |s: &ae::PF_AdvItemSuite1| {
                    err = s.PF_TouchActiveItem.unwrap()();
                },
            );
            return err;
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

/// A general plug-in in two independent processes. The first chooses a tool
/// and updates four swatches; the second must read those values from BAE.
///
/// # Safety
/// Called at entry with the host's suite broker.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    _: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> ae::A_Err {
    let mut first = false;
    let mut tool_ok = false;
    let mut colors_ok = false;
    // SAFETY: interfaces and local values are live through their calls.
    unsafe {
        with(
            &*basic,
            ae::kPFHelperSuite2,
            2,
            |s: &ae::PF_HelperSuite2| {
                let mut active = 0;
                let pen = ae::PF_ExtendedSuiteTool_PEN_ADD_POINT as ae::PF_ExtendedSuiteTool;
                if s.PF_GetCurrentExtendedTool.unwrap()(&mut active) != 0 {
                    return;
                }
                first = active == 1;
                if first {
                    let mut legacy = 99;
                    for (tool, expected) in [(13, 7), (28, 0), (0, 0)] {
                        if s.PF_SetCurrentExtendedTool.unwrap()(tool) != 0
                            || s.PF_GetCurrentExtendedTool.unwrap()(&mut active) != 0
                            || active != tool
                        {
                            return;
                        }
                        let mut rc = 3;
                        with(
                            &*basic,
                            ae::kPFHelperSuite,
                            1,
                            |old: &ae::PF_HelperSuite1| {
                                rc = old.PF_GetCurrentTool.unwrap()(&mut legacy);
                            },
                        );
                        if rc != 0 || legacy != expected {
                            return;
                        }
                    }
                    if s.PF_SetCurrentExtendedTool.unwrap()(pen) != 0 {
                        return;
                    }
                }
                tool_ok = s.PF_GetCurrentExtendedTool.unwrap()(&mut active) == 0 && active == pen;
            },
        );
        with(
            &*basic,
            ae::kAEGPUtilitySuite,
            13,
            |s: &ae::AEGP_UtilitySuite6| {
                let color = |x| ae::AEGP_ColorVal {
                    redF: x,
                    greenF: 0.25,
                    blueF: 0.75,
                    alphaF: 1.0,
                };
                if first
                    && (s.AEGP_PaintPalSetForeColor.unwrap()(&color(0.125)) != 0
                        || s.AEGP_PaintPalSetBackColor.unwrap()(&color(0.25)) != 0
                        || s.AEGP_CharPalSetFillColor.unwrap()(&color(0.5)) != 0
                        || s.AEGP_CharPalSetStrokeColor.unwrap()(&color(0.875)) != 0)
                {
                    return;
                }
                let mut swatch = color(0.0);
                let mut there = 0;
                let is = |c: &ae::AEGP_ColorVal, x| {
                    [c.redF, c.greenF, c.blueF, c.alphaF] == [x, 0.25, 0.75, 1.0]
                };
                colors_ok = s.AEGP_PaintPalGetForeColor.unwrap()(&mut swatch) == 0
                    && is(&swatch, 0.125)
                    && s.AEGP_PaintPalGetBackColor.unwrap()(&mut swatch) == 0
                    && is(&swatch, 0.25)
                    && s.AEGP_CharPalGetFillColor.unwrap()(&mut there, &mut swatch) == 0
                    && there != 0
                    && is(&swatch, 0.5)
                    && s.AEGP_CharPalGetStrokeColor.unwrap()(&mut there, &mut swatch) == 0
                    && there != 0
                    && is(&swatch, 0.875);
            },
        );
    }
    if tool_ok && colors_ok { 0 } else { 515 }
}

/// # Safety
/// The host passes the live basic suite during plug-in registration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FloatMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    _: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> ae::A_Err {
    let mut result = 515;
    // SAFETY: the suite and both arguments are valid during registration.
    unsafe {
        with(
            &*basic,
            ae::kAEGPUtilitySuite,
            13,
            |s: &ae::AEGP_UtilitySuite6| {
                let toggle = s.AEGP_ShowHideAllFloaters.unwrap();
                result = toggle(0);
                if result == 0 {
                    result = toggle(1);
                }
            },
        );
    }
    result
}
