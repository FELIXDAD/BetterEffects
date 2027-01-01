//! Manual probes for a disposable project. Each entry is packaged separately.
#![allow(clippy::unnecessary_cast)]
use after_effects_sys as ae;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, Ordering};
#[allow(dead_code)]
#[path = "../examiner/log.rs"]
mod log;
mod support;
use support::*;

type E = ae::A_Err;
static BASIC: AtomicPtr<ae::SPBasicSuite> = AtomicPtr::new(null_mut());
static OWNER: AtomicI32 = AtomicI32::new(0);
static SEQUENCE: AtomicU32 = AtomicU32::new(1);

fn record(step: &str, err: i32, value: &str) {
    let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let at = std::thread::current().id();
    log::note("session", step, "0101", err, &format!("{n} {at:?} {value}"));
}
mod edits;
mod events;
mod menus;
mod panel;
mod pictures;

unsafe fn setup(i: &ae::PF_InData) -> Option<()> {
    // SAFETY: this registration is performed once at global setup.
    unsafe {
        BASIC.store(i.pica_basicP, Ordering::Release);
        let utility = get::<ae::AEGP_UtilitySuite6>(
            ae::kAEGPUtilitySuite,
            ae::kAEGPUtilitySuiteVersion6 as _,
        )?;
        let mut id = 0;
        let e =
            utility.AEGP_RegisterWithAEGP?(null_mut(), c"BAE Session Answers".as_ptr(), &mut id);
        record("register effect", e, "");
        if e != 0 {
            return None;
        }
        OWNER.store(id, Ordering::Release);
        menus::install(2, 3)
    }
}
unsafe fn params(i: &ae::PF_InData, o: &mut ae::PF_OutData) -> E {
    // SAFETY: host consumes the given parameter records during setup.
    unsafe {
        let mut d: ae::PF_ParamDef = std::mem::zeroed();
        d.uu.id = 1;
        d.param_type = ae::PF_Param_SLIDER;
        d.flags = ae::PF_ParamFlag_SUPERVISE as _;
        d.name_do_not_use_directly[0] = b'S' as _;
        d.u.sd.valid_max = 100;
        d.u.sd.slider_max = 100;
        let Some(add) = i.inter.add_param else {
            return 1;
        };
        let e = add(i.effect_ref, -1, &mut d);
        if e != 0 {
            return e;
        }
        let mut topic: ae::PF_ParamDef = std::mem::zeroed();
        topic.uu.id = 2;
        topic.param_type = ae::PF_Param_NO_DATA;
        topic.ui_flags = ae::PF_PUI_CONTROL as _;
        topic.ui_width = 110;
        topic.ui_height = 28;
        topic.name_do_not_use_directly[0] = b'Q' as _;
        let e = add(i.effect_ref, -1, &mut topic);
        if e != 0 {
            return e;
        }
        o.num_params = 3;
        let mut ui: ae::PF_CustomUIInfo = std::mem::zeroed();
        ui.events =
            (ae::PF_CustomEFlag_EFFECT | ae::PF_CustomEFlag_COMP | ae::PF_CustomEFlag_LAYER) as _;
        let Some(register) = i.inter.register_ui else {
            return 1;
        };
        register(i.effect_ref, &mut ui)
    }
}

unsafe fn render(i: &ae::PF_InData, out: *mut ae::PF_LayerDef, value: i32) -> Option<()> {
    // SAFETY: compositing test images are 8-bit. Only the center pixel of
    // the local result in the preview fixture is marked by this effect.
    unsafe {
        let (n, item, l) = current(i)?;
        let once = |what: &str| log::first(&format!("{n} {what}"));
        match n.as_str() {
            "BAE Preview" => {
                let pf = out.as_mut()?;
                if !pf.data.is_null()
                    && (1..=512).contains(&pf.width)
                    && (1..=512).contains(&pf.height)
                    && (4 * pf.width..=65536).contains(&pf.rowbytes)
                    && pf.world_flags as u32 & ae::PF_WorldFlag_DEEP as u32 == 0
                {
                    let byte = (pf.height / 2) * pf.rowbytes + 4 * (pf.width / 2);
                    let pixel = pf.data.cast::<u8>().add(byte as usize).cast::<[u8; 4]>();
                    pixel.write_unaligned([255, 255, value.clamp(0, 100) as u8, 255]);
                }
            }
            "BAE Film" if once("film") => film(comp(item)?, false)?,
            "BAE Audio" if once("mix") => menus::audio("render")?,
            "BAE Outer" if once("nested") => pictures::nested(item)?,
            "BAE Depth" if once("sequence") => pictures::depth(i)?,
            "BAE Generic" => {
                let api = get::<ae::AEGP_LayerSuite9>(
                    ae::kAEGPLayerSuite,
                    ae::kAEGPLayerSuiteVersion9 as _,
                )?;
                let mut index = -1;
                if api.AEGP_GetLayerIndex?(l, &mut index) == 0
                    && index == 0
                    && once("render caller")
                {
                    generic(comp(item)?, 3)?
                }
            }
            _ => {}
        }
        Some(())
    }
}

/// # Safety
/// Standard effect arguments from the host, valid through this selector.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    values: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: access the parameter array only for selectors providing it.
    unsafe {
        let Some(i) = input.as_ref() else { return 0 };
        if cmd == ae::PF_Cmd_GLOBAL_SETUP as i32 {
            (*out).my_version = 1 << 19;
            (*out).out_flags = (ae::PF_OutFlag_CUSTOM_UI
                | ae::PF_OutFlag_WIDE_TIME_INPUT
                | ae::PF_OutFlag_I_USE_AUDIO) as _;
            (*out).out_flags2 =
                (ae::PF_OutFlag2_CUSTOM_UI_ASYNC_MANAGER | ae::PF_OutFlag2_I_USE_3D_CAMERA) as _;
            let _ = setup(i);
        } else if cmd == ae::PF_Cmd_PARAMS_SETUP as i32 {
            return params(i, &mut *out);
        } else if cmd == ae::PF_Cmd_COMPLETELY_GENERAL as i32 {
            let _ = events::answer(i);
        } else if [
            ae::PF_Cmd_EVENT,
            ae::PF_Cmd_USER_CHANGED_PARAM,
            ae::PF_Cmd_RENDER,
        ]
        .contains(&(cmd as _))
        {
            let value = if values.is_null() || (*values.add(1)).is_null() {
                0
            } else {
                (**values.add(1)).u.sd.value
            };
            if cmd == ae::PF_Cmd_EVENT as i32 && !extra.is_null() {
                let _ = events::event(input, extra.cast(), value);
            } else if cmd == ae::PF_Cmd_USER_CHANGED_PARAM as i32 {
                let _ = events::changed(i, value);
            } else if cmd == ae::PF_Cmd_RENDER as i32 {
                if values.is_null() || (*values).is_null() || i.utils.is_null() {
                    return 1;
                }
                let Some(copy) = (*i.utils).copy else {
                    return 1;
                };
                let e = copy(
                    i.effect_ref,
                    &mut (**values).u.ld,
                    output,
                    null_mut(),
                    null_mut(),
                );
                if e == 0 && render(i, output, value).is_none() && log::first("render skip") {
                    record("render skipped", 1, "verify disposable comp and suites")
                }
                return e;
            }
        }
        0
    }
}
