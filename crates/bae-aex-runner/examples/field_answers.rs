//! Reports the arguments of a registered control, old and new sliders,
//! and sampling during an actual render. No project edits or screen reads.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

use after_effects_sys as ae;
use std::ffi::{c_char, c_void};
use std::ptr;

fn label(dst: &mut [c_char], s: &str) {
    for (d, b) in dst.iter_mut().zip(s.bytes()) {
        *d = b as _;
    }
}

fn string(src: &[c_char]) -> String {
    src.iter()
        .take_while(|&&c| c != 0)
        .map(|&c| char::from(c as u8))
        .collect()
}

unsafe fn setup(i: &ae::PF_InData, o: &mut ae::PF_OutData) -> ae::PF_Err {
    // SAFETY: add_param copies each definition. The tag selects its union member.
    unsafe {
        for (index, name) in ["Integer", "Fixed", "Floating", "Area"].iter().enumerate() {
            let mut d: ae::PF_ParamDef = std::mem::zeroed();
            d.uu.id = (index + 1) as _;
            label(&mut d.name_do_not_use_directly, name);
            match index {
                0 => {
                    d.param_type = ae::PF_Param_SLIDER;
                    let p = &mut d.u.sd;
                    (p.slider_max, p.valid_max, p.dephault) = (100, 100, 24);
                    label(&mut p.value_str, "text-I");
                    label(&mut p.value_desc, "desc-I");
                }
                1 => {
                    d.param_type = ae::PF_Param_FIX_SLIDER;
                    let p = &mut d.u.fd;
                    (p.slider_max, p.valid_max, p.dephault) = (100 << 16, 100 << 16, 36 << 16);
                    label(&mut p.value_str, "text-F");
                    label(&mut p.value_desc, "desc-F");
                }
                2 => {
                    d.param_type = ae::PF_Param_FLOAT_SLIDER;
                    let p = &mut d.u.fs_d;
                    (p.slider_max, p.valid_max, p.dephault) = (100., 100., 25.);
                    p.useExponent = 1;
                    p.exponent = 2.;
                    label(&mut p.value_desc, "desc-D");
                }
                _ => {
                    d.param_type = ae::PF_Param_NO_DATA;
                    d.ui_flags = ae::PF_PUI_CONTROL as _;
                    (d.ui_width, d.ui_height) = (101, 33);
                }
            }
            let e = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut d);
            log::note("parameter", name, "PARAMS_SETUP", e as i32, "");
            if e != 0 {
                return e;
            }
        }
        o.num_params = 5;
        let mut u: ae::PF_CustomUIInfo = std::mem::zeroed();
        u.events = (ae::PF_CustomEFlag_EFFECT
            | ae::PF_CustomEFlag_COMP
            | ae::PF_CustomEFlag_LAYER
            | ae::PF_CustomEFlag_PREVIEW) as _;
        (u.comp_ui_width, u.comp_ui_height, u.comp_ui_alignment) =
            (37, 19, ae::PF_UIAlignment_RIGHT as _);
        (u.layer_ui_width, u.layer_ui_height, u.layer_ui_alignment) =
            (41, 23, ae::PF_UIAlignment_TOP as _);
        (
            u.preview_ui_width,
            u.preview_ui_height,
            u.preview_ui_alignment,
        ) = (47, 29, ae::PF_UIAlignment_LEFT as _);
        let e = i.inter.register_ui.unwrap()(i.effect_ref, &mut u);
        log::note(
            "register_ui",
            "sizes",
            "PARAMS_SETUP",
            e as i32,
            &format!("{u:?}"),
        );
        e
    }
}

unsafe fn inspect(params: ae::PF_ParamList, when: &str) {
    if params.is_null() || !log::first(when) {
        return;
    }
    // SAFETY: the three sliders registered above, in the same order.
    unsafe {
        let a = (**params.add(1)).u.sd;
        let b = (**params.add(2)).u.fd;
        let c = (**params.add(3)).u.fs_d;
        log::note(
            "sliders",
            "value, text, description, exponent",
            when,
            0,
            &format!(
                "{} [{}] [{}], {} [{}] [{}], {} [{}] {} {}",
                a.value,
                string(&a.value_str),
                string(&a.value_desc),
                b.value,
                string(&b.value_str),
                string(&b.value_desc),
                c.value,
                string(&c.value_desc),
                c.useExponent,
                c.exponent
            ),
        );
    }
}

unsafe fn sample(i: &ae::PF_InData, src: *mut ae::PF_EffectWorld) {
    // SAFETY: host input for this render. Every successful begin has one end.
    unsafe {
        let u = &*i.utils;
        for allow in [0, 1] {
            let mut p: ae::PF_SampPB = std::mem::zeroed();
            p.src = src;
            p.allow_asynch = allow;
            let show = |p: &ae::PF_SampPB, what: &str, e: ae::PF_Err| {
                log::note(
                    what,
                    &format!("allow {allow}"),
                    "RENDER",
                    e as i32,
                    &format!(
                        "edge {} async {} mask {} mul {} div {}",
                        p.samp_behave,
                        p.allow_asynch,
                        !p.mask0.is_null(),
                        !p.fcm_table.is_null(),
                        !p.fcd_table.is_null()
                    ),
                );
            };
            let e = u.begin_sampling.unwrap()(i.effect_ref, i.quality, 0, &mut p);
            show(&p, "begin_sampling", e);
            if e == 0 {
                let mut pixel = std::mem::zeroed();
                let e = u.subpixel_sample.unwrap()(i.effect_ref, -65536, 0, &p, &mut pixel);
                log::note(
                    "subpixel_sample",
                    "outside",
                    "RENDER",
                    e as i32,
                    &format!("alpha {}", pixel.alpha),
                );
                let e = u.end_sampling.unwrap()(i.effect_ref, i.quality, 0, &mut p);
                show(&p, "end_sampling", e);
            }
        }
        log::note(
            "platform",
            "fpu, app",
            "RENDER",
            0,
            &format!("{} {}", i.what_fpu, u.app.is_some()),
        );
        if let Some(get) = u.get_platform_data {
            for (name, id) in [
                ("RES_REFNUM", ae::PF_PlatData_RES_REFNUM),
                ("SP_PLUG_REF", ae::PF_PlatData_SP_PLUG_REF),
            ] {
                let mut info = [0usize; 4];
                let e = get(i.effect_ref, id as _, info.as_mut_ptr().cast());
                log::note(
                    "get_platform_data",
                    name,
                    "RENDER",
                    e as i32,
                    if info[0] == 0 { "zero" } else { "set" },
                );
            }
        }
    }
}

unsafe fn source(i: &ae::PF_InData) {
    // SAFETY: the acquired suite versions match the layouts. No invented handles.
    unsafe {
        let b = &*i.pica_basicP;
        macro_rules! with_suite {
            ($name:ident, $v:ident, $t:ident, $s:ident, $body:block) => {{
                let mut p = ptr::null();
                let name = ae::$name.as_ptr().cast();
                if b.AcquireSuite.unwrap()(name, ae::$v as _, &mut p) == 0 && !p.is_null() {
                    let $s = &*p.cast::<ae::$t>();
                    $body
                    b.ReleaseSuite.unwrap()(name, ae::$v as _);
                }
            }};
        }
        let mut layer = ptr::null_mut();
        with_suite!(
            kAEGPPFInterfaceSuite,
            kAEGPPFInterfaceSuiteVersion1,
            AEGP_PFInterfaceSuite1,
            s,
            {
                s.AEGP_GetEffectLayer.unwrap()(i.effect_ref, &mut layer);
            }
        );
        if layer.is_null() {
            return;
        }
        let mut item = ptr::null_mut();
        with_suite!(
            kAEGPLayerSuite,
            kAEGPLayerSuiteVersion9,
            AEGP_LayerSuite9,
            s,
            {
                s.AEGP_GetLayerSourceItem.unwrap()(layer, &mut item);
            }
        );
        if item.is_null() {
            return;
        }
        with_suite!(
            kAEGPFootageSuite,
            kAEGPFootageSuiteVersion5,
            AEGP_FootageSuite5,
            s,
            {
                let mut how: ae::AEGP_FootageInterp = std::mem::zeroed();
                let e = s.AEGP_GetFootageInterpretation.unwrap()(item, 0, &mut how);
                let fields = (how.il.type_, how.il.order, how.depthL, how.motion_dB);
                log::note(
                    "AEGP_GetFootageInterpretation",
                    "type, order, depth, motion",
                    "RENDER",
                    e as i32,
                    &format!("{fields:?}"),
                );
            }
        );
    }
}

/// # Safety
/// The host supplies the registered parameters and each selector's data.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    output: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    dst: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: read only the fields belonging to the command.
    unsafe {
        let i = &*input;
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                (*output).my_version = 1 << 19;
                (*output).out_flags =
                    (ae::PF_OutFlag_CUSTOM_UI | ae::PF_OutFlag_SEND_UPDATE_PARAMS_UI) as _;
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => return setup(i, &mut *output),
            c if c == ae::PF_Cmd_UPDATE_PARAMS_UI as u32 => inspect(params, "UPDATE"),
            c if c == ae::PF_Cmd_EVENT as u32 => {
                let x = &*extra.cast::<ae::PF_EventExtra>();
                let w = (**x.contextH).w_type;
                let about = format!("{} {}", w, x.e_type);
                if log::first(&about) {
                    inspect(params, "EVENT");
                    let mut value = format!("flags {}", x.evt_in_flags);
                    if w == ae::PF_Window_EFFECT as ae::PF_WindowType {
                        let e = x.effect_win;
                        value += &format!(
                            " offset {} frame {:?} title {:?}",
                            e.horiz_offset, e.current_frame, e.param_title_frame
                        );
                    } else {
                        let r = (&raw const x.effect_win).cast::<ae::PF_ItemWindowInfo>();
                        value += &format!(" port {:?}", (*r).port_rect);
                    }
                    if x.e_type as u32 == ae::PF_Event_DO_CLICK as u32 {
                        let click = x.u.do_click;
                        value += &format!(
                            " clicks {} modifiers {} ticks {}",
                            click.num_clicks, click.modifiers, click.when
                        );
                    }
                    log::note("event", &about, "EVENT", 0, &value);
                }
            }
            c if c == ae::PF_Cmd_RENDER as u32 => {
                inspect(params, "RENDER");
                let src = &raw mut (**params).u.ld;
                if log::first("samples") {
                    sample(i, src);
                    source(i);
                }
                return (*i.utils).copy.unwrap()(
                    i.effect_ref,
                    src,
                    dst,
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
            }
            c if c == ae::PF_Cmd_TRANSLATE_PARAMS_TO_PREFS as u32 && !extra.is_null() => {
                let x = &*extra.cast::<ae::PF_TranslateParamsToPrefsExtra>();
                log::note(
                    "prefs",
                    "size, buffer",
                    "TRANSLATE",
                    0,
                    &format!("{} {}", x.prefs_sizeLu, !x.prefsPC.is_null()),
                );
            }
            _ => {}
        }
        0
    }
}
