//! Three stock slider controls. Record edits without installing a custom UI.
use after_effects_sys as ae;
use std::ffi::c_void;

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

unsafe fn add(i: &ae::PF_InData) -> ae::PF_Err {
    // SAFETY: add_param copies each initialized definition before returning.
    unsafe {
        for id in 1..=3 {
            let mut d: ae::PF_ParamDef = std::mem::zeroed();
            d.uu.id = id;
            d.flags = ae::PF_ParamFlag_SUPERVISE as _;
            d.name_do_not_use_directly[0] = (b'A' + id as u8 - 1) as _;
            match id {
                1 => {
                    d.param_type = ae::PF_Param_SLIDER;
                    let v = &mut d.u.sd;
                    v.valid_max = 100;
                    v.slider_max = 100;
                    v.value_str[0] = b'J' as _;
                    v.value_desc[0] = b'K' as _;
                }
                2 => {
                    d.param_type = ae::PF_Param_FIX_SLIDER;
                    let v = &mut d.u.fd;
                    v.valid_max = 100 << 16;
                    v.slider_max = 100 << 16;
                    v.precision = 2;
                    v.value_str[0] = b'L' as _;
                    v.value_desc[0] = b'M' as _;
                }
                _ => {
                    d.param_type = ae::PF_Param_FLOAT_SLIDER;
                    let v = &mut d.u.fs_d;
                    v.valid_max = 100.;
                    v.slider_max = 100.;
                    v.precision = 2;
                    v.value_desc[0] = b'N' as _;
                    v.useExponent = 1;
                    v.exponent = 2.;
                }
            }
            let err = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut d);
            if err != 0 {
                return err;
            }
        }
        0
    }
}

unsafe fn inspect(params: ae::PF_ParamList, when: &str) {
    // SAFETY: registered parameters, in the order and types added above.
    unsafe {
        let a = &(**params.add(1)).u.sd;
        let b = &(**params.add(2)).u.fd;
        let c = &(**params.add(3)).u.fs_d;
        log::note(
            "PF_SliderDef",
            "A",
            when,
            0,
            &format!("{} {} {}", a.value, a.value_str[0], a.value_desc[0]),
        );
        log::note(
            "PF_FixedSliderDef",
            "B",
            when,
            0,
            &format!(
                "{} {} {}",
                f64::from(b.value) / 65536.,
                b.value_str[0],
                b.value_desc[0]
            ),
        );
        log::note(
            "PF_FloatSliderDef",
            "C",
            when,
            0,
            &format!(
                "{} {} {} {}",
                c.value, c.value_desc[0], c.useExponent, c.exponent
            ),
        );
    }
}

/// # Safety
/// Standard effect arguments from the host, valid through this command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    params: ae::PF_ParamList,
    output: *mut ae::PF_LayerDef,
    _: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: setup has a writable output and render supplies the input
    // layer and the copy callback for this command.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            (*out).my_version = 1 << 19;
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            (*out).num_params = 4;
            return add(&*input);
        } else if cmd as i64 == ae::PF_Cmd_USER_CHANGED_PARAM as i64 {
            inspect(params, "changed");
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            inspect(params, "render");
            return (*i.utils).copy.unwrap()(
                i.effect_ref,
                &mut (**params).u.ld,
                output,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
    }
    0
}
