//! An effect for tests (`tests/hears.rs`, `tools/windows/plugin_asks.py`) that needs its options
//! dialog when it is added, has a control of its own that takes the A key, and halves the sound
//! of its layer (or makes one, where there is none). In the dialog it asks a question in a message
//! box (Windows only; elsewhere it is as if it was answered with OK). Its control opens another
//! such box when the button is let go, as some open their editor, if there is a file
//! `BAE_TEST_ASKS`.editor; what happens with it is written into the file `BAE_TEST_ASKS`. No code
//! of Adobe's.

// (The bindings' constants are signed on Windows.)
#![allow(clippy::unnecessary_cast)]

use std::ffi::{c_char, c_void};
use std::io::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};

use after_effects_sys as ae;

/// # Safety
/// Called by an AE host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    to: ae::PF_PluginDataPtr,
    has_effect: ae::PF_PluginDataCB2,
    _suites: *mut ae::SPBasicSuite,
    _host: *const c_char,
    _version: *const c_char,
) -> ae::PF_Err {
    let has_effect = has_effect.expect("a host has it");
    // SAFETY: the host's callback, with texts that stay.
    let err = unsafe {
        has_effect(
            to,
            c"Asks First".as_ptr().cast(),
            c"BAE Asks First".as_ptr().cast(),
            c"BAE".as_ptr().cast(),
            c"EffectMain".as_ptr().cast(),
            i32::from_be_bytes(*b"eFKT") as ae::A_long,
            13,
            28,
            0,
            c"".as_ptr().cast(),
        )
    };
    err as ae::PF_Err
}

/// Whether the press the button was let go of began in this process.
static PRESSED: AtomicBool = AtomicBool::new(false);

/// Writes `what` down, with the process it was in.
fn say(what: &str) {
    if let Some(log) = std::env::var_os("BAE_TEST_ASKS") {
        let log = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(log);
        let _ = log.map(|mut log| writeln!(log, "{} {} {what}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros()));
    }
}

/// The button was let go over the control: whether the user says OK in the editor it opens.
fn edits() -> bool {
    let opens = std::env::var_os("BAE_TEST_ASKS").is_some_and(|log| {
        let opens = std::path::PathBuf::from(log).with_extension("editor");
        opens.exists()
    });
    if !opens {
        return false;
    }
    if !PRESSED.swap(false, Ordering::Relaxed) {
        say("let go of nothing");
        return false;
    }
    say("opens");
    let ok = asks();
    say(if ok { "OK" } else { "Cancel" });
    ok
}

/// Whether the user says yes.
fn asks() -> bool {
    #[cfg(windows)]
    // SAFETY: texts that end with a 0; the window belongs to nobody.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IDOK, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW,
        };
        let text = windows_sys::core::w!("Which way?");
        let title = windows_sys::core::w!("BAE Asks First");
        let how = MB_OKCANCEL | MB_SETFOREGROUND | MB_TOPMOST;
        MessageBoxW(std::ptr::null_mut(), text, title, how) == IDOK
    }
    #[cfg(not(windows))]
    true
}

/// A number the host keeps.
///
/// # Safety
/// `i` is the host's.
unsafe fn kept(i: &ae::PF_InData, number: i32) -> ae::PF_Handle {
    // SAFETY: the host's functions for handles.
    unsafe {
        let u = &*i.utils;
        let handle = u.host_new_handle.expect("there")(4);
        *u.host_lock_handle.expect("there")(handle).cast::<i32>() = number;
        u.host_unlock_handle.expect("there")(handle);
        handle
    }
}

/// Draws the control: a bar as long as the number.
///
/// # Safety
/// The host's.
unsafe fn draw(i: &ae::PF_InData, e: &ae::PF_EventExtra, long: f32) {
    // SAFETY: suites as they are documented.
    unsafe {
        let suite = |name: &std::ffi::CStr, version| {
            let mut suite = std::ptr::null();
            let acquire = (*i.pica_basicP).AcquireSuite.expect("there");
            assert_eq!(acquire(name.as_ptr(), version, &mut suite), 0, "{name:?}");
            suite
        };
        let ui = &*suite(c"PF Effect Custom UI Suite", 2).cast::<ae::PF_EffectCustomUISuite2>();
        let mut on = std::ptr::null_mut();
        ui.PF_GetDrawingReference.expect("there")(e.contextH, &mut on);
        let bot = &*suite(c"DRAWBOT Draw Suite", 1).cast::<ae::DRAWBOT_DrawbotSuite1>();
        let mut surface = std::ptr::null_mut();
        bot.GetSurface.expect("there")(on, &mut surface);
        let paint = &*suite(c"DRAWBOT Surface Suite", 2).cast::<ae::DRAWBOT_SurfaceSuite2>();
        let color = ae::DRAWBOT_ColorRGBA {
            red: 1.0,
            green: 0.5,
            blue: 0.0,
            alpha: 1.0,
        };
        let frame = e.effect_win.current_frame;
        let rect = ae::DRAWBOT_RectF32 {
            left: frame.left as f32,
            top: frame.top as f32,
            width: long.max(1.0),
            height: (frame.bottom - frame.top) as f32,
        };
        paint.PaintRect.expect("there")(surface, &color, &rect);
    }
}

use std::ffi::CStr;
use std::ptr::null_mut;
unsafe fn suite<T>(basic: *const ae::SPBasicSuite, name: &CStr, version: i32) -> &'static T {
    let mut suite = std::ptr::null();
    // SAFETY: as the caller says.
    unsafe {
        let acquire = (*basic).AcquireSuite.expect("there");
        assert_eq!(acquire(name.as_ptr(), version, &mut suite), 0, "{name:?}");
        &*suite.cast()
    }
}

const ASSET: &[u8] = b"textures/own-map-3247.png";
static WAIT: std::sync::atomic::AtomicPtr<i32> = std::sync::atomic::AtomicPtr::new(null_mut());
static TURNS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

unsafe extern "C" fn idle(
    _: ae::AEGP_GlobalRefcon,
    _: ae::AEGP_IdleRefcon,
    _: *mut ae::A_long,
) -> ae::A_Err {
    if !WAIT.load(Ordering::Relaxed).is_null() && TURNS.fetch_add(1, Ordering::Relaxed) == 4 {
        let p = WAIT.swap(null_mut(), Ordering::Relaxed);
        unsafe { *p = 1 };
        say("idle committed");
    }
    0
}

unsafe fn live(i: &ae::PF_InData, value: i32, ptr: bool) -> ae::PF_Handle {
    if !ptr {
        return unsafe { kept(i, value) };
    }
    unsafe {
        let h = (*i.utils).host_new_handle.unwrap()(8);
        let memory = (*i.utils).host_lock_handle.unwrap()(h);
        memory
            .cast::<*mut i32>()
            .write_unaligned(Box::into_raw(Box::new(value)));
        (*i.utils).host_unlock_handle.unwrap()(h);
        h
    }
}
unsafe fn data(i: &ae::PF_InData, ptr: bool) -> *mut i32 {
    unsafe {
        let h = i.sequence_data;
        let p = (*i.utils).host_lock_handle.unwrap()(h);
        let result = if ptr {
            p.cast::<*mut i32>().read_unaligned()
        } else {
            p.cast::<i32>()
        };
        (*i.utils).host_unlock_handle.unwrap()(h);
        result
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    in_data: *mut ae::PF_InData,
    out_data: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    unsafe {
        let (i, o) = (&*in_data, &mut *out_data);
        let mode = std::env::var("BAE_PROBE_CASE").unwrap_or_default();
        let pointer = mode == "pointer";
        let arb = mode == "arb";
        let large = true; let BIG = (mode.parse::<usize>().unwrap()) << 20;
        let utils = || &*i.utils;
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                o.my_version = 1 << 19;
                o.out_flags = (ae::PF_OutFlag_CUSTOM_UI as u32
                    | ae::PF_OutFlag_SEQUENCE_DATA_NEEDS_FLATTENING as u32)
                    as _;
                if !pointer {
                    o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_GET_FLATTENED_SEQUENCE_DATA as _;
                }
                if mode == "idle" {
                    let utility: &ae::AEGP_UtilitySuite6 =
                        suite(i.pica_basicP, c"AEGP Utility Suite", 13);
                    let mut id = 0;
                    assert_eq!(
                        utility.AEGP_RegisterWithAEGP.unwrap()(
                            null_mut(),
                            c"Asks First".as_ptr(),
                            &mut id
                        ),
                        0
                    );
                    let hooks: &ae::AEGP_RegisterSuite5 =
                        suite(i.pica_basicP, c"AEGP Register Suite", 6);
                    assert_eq!(
                        hooks.AEGP_RegisterIdleHook.unwrap()(id, Some(idle), null_mut()),
                        0
                    );
                }
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                let mut bar: ae::PF_ParamDef = std::mem::zeroed();
                bar.uu.id = 1;
                bar.param_type = ae::PF_Param_FLOAT_SLIDER;
                for (to, from) in bar.name_do_not_use_directly.iter_mut().zip(b"Bar") {
                    *to = *from as _;
                }
                bar.ui_flags = ae::PF_PUI_CONTROL as _;
                (bar.ui_width, bar.ui_height) = (160, 40);
                let values = &mut bar.u.fs_d;
                (values.valid_max, values.slider_max) = (100., 100.);
                (values.value, values.dephault) = (50., 50.);
                i.inter.add_param.unwrap()(i.effect_ref, -1, &mut bar);
                let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
                ui.events = ae::PF_CustomEFlag_EFFECT as _;
                i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
                o.num_params = 2;
                if arb {
                    let mut def: ae::PF_ParamDef = std::mem::zeroed();
                    def.uu.id = 2;
                    def.param_type = ae::PF_Param_ARBITRARY_DATA;
                    def.u.arb_d.id = 2;
                    def.u.arb_d.dephault = Box::into_raw(Box::new(0i32)).cast();
                    for (to, from) in def.name_do_not_use_directly.iter_mut().zip(b"Data") {
                        *to = *from as _;
                    }
                    i.inter.add_param.unwrap()(i.effect_ref, -1, &mut def);
                    o.num_params = 3;
                }
            }
            c if c == ae::PF_Cmd_ARBITRARY_CALLBACK as u32 => {
                let e = &mut *extra.cast::<ae::PF_ArbParamsExtra>();
                let make = |x: i32| Box::into_raw(Box::new(x)).cast();
                match e.which_function as u32 {
                    f if f == ae::PF_Arbitrary_FLAT_SIZE_FUNC as u32 => {
                        *e.u.flat_size_func_params.flat_data_sizePLu = 4
                    }
                    f if f == ae::PF_Arbitrary_FLATTEN_FUNC as u32 => {
                        let p = &e.u.flatten_func_params;
                        p.flat_dataPV
                            .cast::<i32>()
                            .write_unaligned(*p.arbH.cast::<i32>());
                    }
                    f if f == ae::PF_Arbitrary_UNFLATTEN_FUNC as u32 => {
                        let p = &e.u.unflatten_func_params;
                        if p.buf_sizeLu != 4 {
                            return ae::PF_Err_BAD_CALLBACK_PARAM as _;
                        }
                        *p.arbPH = make(p.flat_dataPV.cast::<i32>().read_unaligned());
                    }
                    f if f == ae::PF_Arbitrary_COPY_FUNC as u32 => {
                        let p = &e.u.copy_func_params;
                        *p.dst_arbPH = make(*p.src_arbH.cast::<i32>());
                    }
                    f if f == ae::PF_Arbitrary_DISPOSE_FUNC as u32 => {
                        drop(Box::from_raw(e.u.dispose_func_params.arbH.cast::<i32>()))
                    }
                    _ => return ae::PF_Err_BAD_CALLBACK_PARAM as _,
                }
            }
            c if c == ae::PF_Cmd_SEQUENCE_SETUP as u32 => o.sequence_data = live(i, 0, pointer),
            c if c == ae::PF_Cmd_SEQUENCE_RESETUP as u32 => {
                let u = utils();
                let n = u.host_get_handle_size.unwrap()(i.sequence_data) as usize;
                if n != 4 && n != BIG {
                    return ae::PF_Err_BAD_CALLBACK_PARAM as _;
                }
                let raw = u.host_lock_handle.unwrap()(i.sequence_data).cast::<u8>();
                let v = raw.cast::<i32>().read_unaligned();
                if large && v == 1 {
                    if n != BIG
                        || *raw.add(BIG - 1) != 173
                        || std::slice::from_raw_parts(raw.add(128), ASSET.len()) != ASSET
                    {
                        say("bad payload");
                        return ae::PF_Err_BAD_CALLBACK_PARAM as _;
                    }
                }
                say(&format!("restored {v} bytes {n}"));
                u.host_unlock_handle.unwrap()(i.sequence_data);
                u.host_dispose_handle.unwrap()(i.sequence_data);
                o.sequence_data = live(i, v, pointer);
            }
            c if c == ae::PF_Cmd_SEQUENCE_SETDOWN as u32 => {
                if !i.sequence_data.is_null() {
                    let ptr = data(i, pointer);
                    if WAIT.load(Ordering::Relaxed) == ptr {
                        WAIT.store(null_mut(), Ordering::Relaxed);
                    }
                    if pointer {
                        drop(Box::from_raw(ptr));
                    }
                    utils().host_dispose_handle.unwrap()(i.sequence_data);
                }
            }
            c if c == ae::PF_Cmd_GET_FLATTENED_SEQUENCE_DATA as u32
                || c == ae::PF_Cmd_SEQUENCE_FLATTEN as u32 =>
            {
                let u = utils();
                let p = data(i, pointer);
                let v = *p;
                say(&format!("packed {v}"));
                if large && v == 1 {
                    let h = u.host_new_handle.unwrap()(BIG as _);
                    let raw = u.host_lock_handle.unwrap()(h).cast::<u8>();
                    raw.cast::<i32>().write_unaligned(v);
                    raw.add(128)
                        .copy_from_nonoverlapping(ASSET.as_ptr(), ASSET.len());
                    *raw.add(BIG - 1) = 173;
                    u.host_unlock_handle.unwrap()(h);
                    o.sequence_data = h;
                } else {
                    o.sequence_data = kept(i, v);
                }
                if c == ae::PF_Cmd_SEQUENCE_FLATTEN as u32 {
                    if pointer {
                        drop(Box::from_raw(p));
                    }
                    u.host_dispose_handle.unwrap()(i.sequence_data);
                }
            }
            c if c == ae::PF_Cmd_EVENT as u32 => {
                let e = &mut *extra.cast::<ae::PF_EventExtra>();
                match e.e_type {
                    t if t == ae::PF_Event_DRAW as ae::PF_EventType => draw(i, e, 66.),
                    t if t == ae::PF_Event_DO_CLICK as ae::PF_EventType => {
                        PRESSED.store(true, Ordering::Relaxed);
                        say("press");
                        e.u.do_click.send_drag = 1;
                        e.evt_out_flags |= ae::PF_EO_HANDLED_EVENT as ae::PF_EventOutFlags;
                    }
                    t if t == ae::PF_Event_DRAG as ae::PF_EventType
                        && e.u.do_click.last_time != 0
                        && edits() =>
                    {
                        if mode == "idle" {
                            TURNS.store(0, Ordering::Relaxed);
                            WAIT.store(data(i, false), Ordering::Relaxed);
                            let u: &ae::AEGP_UtilitySuite6 =
                                suite(i.pica_basicP, c"AEGP Utility Suite", 13);
                            u.AEGP_CauseIdleRoutinesToBeCalled.unwrap()();
                            say("idle queued");
                        } else if arb {
                            *(**params.add(2)).u.arb_d.value.cast::<i32>() = 1;
                        } else {
                            *data(i, pointer) = 1;
                        }
                        o.out_flags |= ae::PF_OutFlag_FORCE_RERENDER as ae::PF_OutFlags;
                    }
                    _ => {}
                }
            }
            c if c == ae::PF_Cmd_RENDER as u32 => {
                let v = if arb {
                    *(**params.add(2)).u.arb_d.value.cast::<i32>()
                } else {
                    *data(i, pointer)
                };
                say(&format!("render {v}"));
                let out = &mut *output;
                for y in 0..out.height as usize {
                    let row = std::slice::from_raw_parts_mut(
                        out.data.cast::<u8>().add(y * out.rowbytes as usize),
                        4 * out.width as usize,
                    );
                    for p in row.chunks_exact_mut(4) {
                        p.copy_from_slice(if v == 1 {
                            &[255, 255, 0, 255]
                        } else {
                            &[255, 0, 0, 255]
                        });
                    }
                }
            }
            _ => {}
        }
    }
    0
}
