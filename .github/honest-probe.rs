//! Focused AE questions. Built as a separate cdylib beside examples/examiner.
//! Use only on a fresh solid. The supervised slider's 28th step opts in to
//! temporary focus/panel changes. It never submits fake registration tables.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr;

const PARAMS: i32 = 5;
const WHEN: &str = "SMART_RENDER";

unsafe fn with<T>(i: &ae::PF_InData, name: &[u8], version: i32, ask: impl FnOnce(&T)) {
    let n = name.as_ptr().cast();
    let mut table = ptr::null();
    unsafe {
        let basic = &*i.pica_basicP;
        let code = basic.AcquireSuite.unwrap()(n, version, &mut table);
        if code == 0 && !table.is_null() {
            ask(&*table.cast());
            basic.ReleaseSuite.unwrap()(n, version);
        } else {
            log::note(
                "acquire",
                &String::from_utf8_lossy(&name[..name.len() - 1]),
                "setup",
                code,
                "",
            );
        }
    }
}

macro_rules! ask {
    ($s:ident, $f:ident($($arg:expr),*)) => {{
        log::at(stringify!($f));
        match $s.$f { Some(f) => f($($arg),*) as i32, None => -1 }
    }};
}

unsafe fn param(i: &ae::PF_InData, id: i32, title: &[u8]) -> i32 {
    unsafe {
        let mut d: ae::PF_ParamDef = zeroed();
        d.uu.id = id;
        for (t, &s) in d.name_do_not_use_directly.iter_mut().zip(title) {
            *t = s as _;
        }
        if (2..=3).contains(&id) {
            d.param_type = ae::PF_Param_LAYER as _;
            if id == 3 {
                d.flags = ae::PF_ParamFlag_LAYER_PARAM_IS_TRACKMATTE as _;
            }
        } else {
            d.param_type = ae::PF_Param_SLIDER as _;
            d.u.sd.valid_max = 100;
            d.u.sd.slider_max = 100;
            if id == 1 {
                d.flags = ae::PF_ParamFlag_SUPERVISE as _;
            }
            if id == 4 {
                d.ui_flags = ae::PF_PUI_CONTROL as _;
                d.ui_width = 48;
                d.ui_height = 12;
            }
        }
        i.inter.add_param.unwrap()(i.effect_ref, -1, &mut d)
    }
}

unsafe fn changed(i: &ae::PF_InData, step: i32) {
    let when = format!("USER_CHANGED_PARAM {step}");
    unsafe {
        with(i, ae::kPFHelperSuite, 1, |s: &ae::PF_HelperSuite1| {
            let mut tool = -1;
            let e = ask!(s, PF_GetCurrentTool(&mut tool));
            log::note(
                "AE Plugin Helper Suite",
                "PF_GetCurrentTool",
                &when,
                e,
                &tool.to_string(),
            );
        });
        if step != 28 || !log::first("windows") {
            return;
        }
        with(i, ae::kPFAdvAppSuite, 2, |s: &ae::PF_AdvAppSuite2| {
            let name = "PF AE Adv App Suite";
            let saved = ask!(s, PF_SaveBackgroundState());
            log::note(name, "PF_SaveBackgroundState", &when, saved, "");
            if saved == 0 {
                let raised = ask!(s, PF_ForceForeground());
                let restored = ask!(s, PF_RestoreBackgroundState());
                log::note(name, "PF_ForceForeground", &when, raised, "");
                log::note(name, "PF_RestoreBackgroundState", &when, restored, "");
            }
        });
        with(
            i,
            ae::kAEGPUtilitySuite,
            13,
            |s: &ae::AEGP_UtilitySuite6| {
                let first = ask!(s, AEGP_ShowHideAllFloaters(0));
                let second = (first == 0).then(|| ask!(s, AEGP_ShowHideAllFloaters(0)));
                log::note(
                    "AEGP Utility Suite",
                    "AEGP_ShowHideAllFloaters",
                    &when,
                    first,
                    &format!("restore {second:?}"),
                );
            },
        );
    }
}

unsafe fn channels(i: &ae::PF_InData) {
    let name = "PF AE Channel Suite";
    unsafe {
        with(i, ae::kPFChannelSuite1, 1, |s: &ae::PF_ChannelSuite1| {
            let mut n = -7;
            let (mut reference, mut desc) = (zeroed(), zeroed());
            let e = ask!(s, PF_GetLayerChannelCount(i.effect_ref, 0, &mut n));
            log::note(name, "PF_GetLayerChannelCount", WHEN, e, &n.to_string());
            let mut found = 7;
            let e = ask!(
                s,
                PF_GetLayerChannelIndexedRefAndDesc(
                    i.effect_ref,
                    0,
                    0,
                    &mut found,
                    &mut reference,
                    &mut desc
                )
            );
            log::note(
                name,
                "PF_GetLayerChannelIndexedRefAndDesc 0",
                WHEN,
                e,
                &format!("found {found}"),
            );
            // An unrecognized private type, deliberately absent from a solid.
            let ty = i32::from_be_bytes(*b"BAE?");
            found = 7;
            let e = ask!(
                s,
                PF_GetLayerChannelTypedRefAndDesc(
                    i.effect_ref,
                    0,
                    ty,
                    &mut found,
                    &mut reference,
                    &mut desc
                )
            );
            log::note(
                name,
                "PF_GetLayerChannelTypedRefAndDesc BAE?",
                WHEN,
                e,
                &format!("found {found}"),
            );
        });
    }
}

/// # Safety
/// The host's pointers for their respective commands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    output: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    _: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    unsafe {
        let (i, o) = (&*input, &mut *output);
        match cmd as u32 {
            ae::PF_Cmd_GLOBAL_SETUP => {
                o.my_version = 1 << 19;
                o.out_flags =
                    (ae::PF_OutFlag_CUSTOM_UI | ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI) as _;
                o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as _;
            }
            ae::PF_Cmd_PARAMS_SETUP => {
                for (id, name) in [
                    (1, b"Do" as &[u8]),
                    (2, b"Ordinary"),
                    (3, b"Matte"),
                    (4, b"Context"),
                ] {
                    log::at("add_param");
                    let e = param(i, id, name);
                    log::note(
                        "parameter",
                        std::str::from_utf8(name).unwrap(),
                        "PARAMS_SETUP",
                        e,
                        "",
                    );
                    if e != 0 {
                        return e;
                    }
                }
                o.num_params = PARAMS;
                let mut ui: ae::PF_CustomUIInfo = zeroed();
                ui.events = ae::PF_CustomEFlag_EFFECT as _;
                let e = i.inter.register_ui.unwrap()(i.effect_ref, &mut ui);
                log::note("UI", "register_ui", "PARAMS_SETUP", e, "");
            }
            ae::PF_Cmd_USER_CHANGED_PARAM => {
                if (*extra.cast::<ae::PF_UserChangedParamExtra>()).param_index == 1 {
                    changed(i, (**params.add(1)).u.sd.value);
                }
            }
            ae::PF_Cmd_EVENT => {
                let x = &*extra.cast::<ae::PF_EventExtra>();
                if !x.contextH.is_null() && log::first(&format!("event {}", x.e_type)) {
                    with(i, ae::kPFAdvItemSuite, 1, |s: &ae::PF_AdvItemSuite1| {
                        let mut enabled = 7;
                        let e = ask!(s, PF_EffectIsActiveOrEnabled(x.contextH, &mut enabled));
                        log::note(
                            "PF AE Adv Item Suite",
                            "PF_EffectIsActiveOrEnabled",
                            &format!("event {}", x.e_type),
                            e,
                            &enabled.to_string(),
                        );
                    });
                }
            }
            ae::PF_Cmd_SMART_PRE_RENDER => {
                let x = &*extra.cast::<ae::PF_PreRenderExtra>();
                let r = &(*x.input).output_request;
                for id in [0, 2, 3] {
                    let mut result: ae::PF_CheckoutResult = zeroed();
                    log::at("checkout_layer");
                    let e = (*x.cb).checkout_layer.unwrap()(
                        i.effect_ref,
                        id,
                        id,
                        r,
                        i.current_time,
                        i.time_step,
                        i.time_scale,
                        &mut result,
                    );
                    if id == 0 {
                        if e != 0 {
                            return e;
                        }
                        (*x.output).result_rect = result.result_rect;
                        (*x.output).max_result_rect = result.max_result_rect;
                    } else {
                        log::note(
                            "PF_PreRenderCallbacks",
                            &format!("checkout_layer {id}"),
                            "SMART_PRE_RENDER",
                            e,
                            &format!(
                                "{}x{} solid {}",
                                result.ref_width, result.ref_height, result.solid
                            ),
                        );
                    }
                }
            }
            ae::PF_Cmd_SMART_RENDER => {
                let x = &*extra.cast::<ae::PF_SmartRenderExtra>();
                if let Some(abort) = i.inter.abort {
                    log::at("abort");
                    let e = abort(i.effect_ref);
                    log::note("in_data->inter", "abort", WHEN, e, "");
                    if e != 0 {
                        return e;
                    }
                }
                if log::first("channels") {
                    channels(i);
                }
                let (mut a, mut b) = (ptr::null_mut(), ptr::null_mut());
                let e = (*x.cb).checkout_layer_pixels.unwrap()(i.effect_ref, 0, &mut a);
                if e != 0 {
                    return e;
                }
                let e = (*x.cb).checkout_output.unwrap()(i.effect_ref, &mut b);
                if e != 0 {
                    return e;
                }
                if !a.is_null() && !b.is_null() {
                    let none = ptr::null_mut();
                    return (*i.utils).copy.unwrap()(i.effect_ref, a, b, none, none);
                }
            }
            _ => {}
        }
    }
    0
}
