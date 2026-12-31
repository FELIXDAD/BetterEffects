//! A SmartFX effect that reads two lights at 200 past times in one frame.
//! Run tools/aex-examiner/light_history.js in an empty project and render at
//! 8 s. Inspect the final SMART_RENDER in BAE_EXAMINER/answers.tsv. The scene
//! puts a light with an expression above one with keys.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::{
    ffi::{c_char, c_void},
    mem::zeroed,
    ptr,
};

/// # Safety
/// The host passes a valid registration callback and its context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PluginDataEntryFunction2(
    to: ae::PF_PluginDataPtr,
    callback: ae::PF_PluginDataCB2,
    _suites: *mut ae::SPBasicSuite,
    _host: *const c_char,
    _version: *const c_char,
) -> ae::PF_Err {
    let name = c"BAE Light History".as_ptr();
    // SAFETY: the callback and context are paired. All strings are static.
    unsafe {
        callback.unwrap()(
            to,
            name.cast(),
            name.cast(),
            c"BAE".as_ptr().cast(),
            c"EffectMain".as_ptr().cast(),
            i32::from_be_bytes(*b"eFKT") as ae::A_long,
            13,
            28,
            0,
            c"".as_ptr().cast(),
        ) as ae::PF_Err
    }
}

// SAFETY: the caller keeps the command alive until all suites are released.
unsafe fn history(input: &ae::PF_InData) {
    // SAFETY: all handles are from this command. Out values are local to the call.
    unsafe {
        let basic = &*input.pica_basicP;
        let suites = [
            (ae::kAEGPPFInterfaceSuite.as_ptr(), 1),
            (
                ae::kAEGPLayerSuite.as_ptr(),
                ae::kAEGPLayerSuiteVersion9 as i32,
            ),
            (
                ae::kAEGPStreamSuite.as_ptr(),
                ae::kAEGPStreamSuiteVersion6 as i32,
            ),
            (
                ae::kAEGPLightSuite.as_ptr(),
                ae::kAEGPLightSuiteVersion3 as i32,
            ),
        ];
        let mut acquired = suites.len();
        let mut tables = [ptr::null(); 4];
        for (index, (out, (name, version))) in tables.iter_mut().zip(suites).enumerate() {
            let code = basic.AcquireSuite.unwrap()(name.cast(), version, out);
            if code != 0 || out.is_null() {
                acquired = index;
                log::note(
                    "acquire",
                    &acquired.to_string(),
                    "SMART_RENDER",
                    code,
                    "missing",
                );
                break;
            }
        }
        if acquired == suites.len() {
            read_lights(
                input,
                &*tables[0].cast(),
                &*tables[1].cast(),
                &*tables[2].cast(),
                &*tables[3].cast(),
            );
        }
        for (name, version) in suites.into_iter().take(acquired).rev() {
            basic.ReleaseSuite.unwrap()(name.cast(), version);
        }
    }
}

unsafe fn read_lights(
    input: &ae::PF_InData,
    interface: &ae::AEGP_PFInterfaceSuite1,
    layers: &ae::AEGP_LayerSuite9,
    streams: &ae::AEGP_StreamSuite6,
    lights: &ae::AEGP_LightSuite3,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DRAWS: AtomicUsize = AtomicUsize::new(0);
    let pass = DRAWS.fetch_add(1, Ordering::Relaxed);
    let when = &format!("SMART_RENDER {} {pass}", std::process::id());
    // SAFETY: the suites belong to the current SMART_RENDER. All output pointers
    // are to initialized local variables. Only a position is read as three_d.
    unsafe {
        let (mut owner, mut comp, mut count) = (ptr::null_mut(), ptr::null_mut(), 0);
        if interface.AEGP_GetEffectLayer.unwrap()(input.effect_ref, &mut owner) != 0
            || owner.is_null()
            || layers.AEGP_GetLayerParentComp.unwrap()(owner, &mut comp) != 0
            || comp.is_null()
            || layers.AEGP_GetCompNumLayers.unwrap()(comp, &mut count) != 0
        {
            log::note("layers", "lookup", when, 1, "missing");
            return;
        }
        log::note(
            "layers",
            "clock",
            when,
            0,
            &format!(
                "{count} {} {} {} {}",
                input.current_time, input.time_step, input.local_time_step, input.time_scale
            ),
        );
        // A separate control asks at exactly the same times as the lights.
        // This exercises PF_CHECKOUT_PARAM independently of scene sampling.
        for frame in (0..200).rev() {
            let mut def: ae::PF_ParamDef = zeroed();
            let error =
                input.inter.checkout_param.unwrap()(input.effect_ref, 1, frame, 1, 25, &mut def);
            let mut checked_in = -1;
            let mut amount = -1;
            if error == 0 {
                if def.param_type == ae::PF_Param_SLIDER {
                    amount = def.u.sd.value;
                }
                checked_in = input.inter.checkin_param.unwrap()(input.effect_ref, &mut def);
            }
            log::note(
                "parameter",
                &frame.to_string(),
                when,
                error,
                &format!("{amount} {checked_in}"),
            );
        }
        for index in 0..count {
            let (mut layer, mut kind) = (ptr::null_mut(), -1);
            if layers.AEGP_GetCompLayerByIndex.unwrap()(comp, index, &mut layer) != 0
                || layer.is_null()
                || layers.AEGP_GetLayerObjectType.unwrap()(layer, &mut kind) != 0
                || kind != ae::AEGP_ObjectType_LIGHT as ae::AEGP_ObjectType
            {
                continue;
            }
            let mut light = 77;
            let error = lights.AEGP_GetLightType.unwrap()(layer, &mut light);
            log::note("light", &index.to_string(), when, error, &light.to_string());
            for frame in (0..200).rev() {
                let t = ae::A_Time {
                    value: frame,
                    scale: 25,
                };
                let mut m: ae::A_Matrix4 = zeroed();
                let (mut value, mut ty): (ae::AEGP_StreamVal2, _) = (zeroed(), 0);
                let transform = layers.AEGP_GetLayerToWorldXform.unwrap()(layer, &t, &mut m);
                let position = streams.AEGP_GetLayerStreamValue.unwrap()(
                    layer,
                    ae::AEGP_LayerStream_POSITION as _,
                    ae::AEGP_LTimeMode_CompTime as _,
                    &t,
                    0,
                    &mut value,
                    &mut ty,
                );
                let [x, y, z, _] = m.mat[3];
                let v = if position == 0
                    && (ty == ae::AEGP_StreamType_ThreeD_SPATIAL as ae::AEGP_StreamType
                        || ty == ae::AEGP_StreamType_ThreeD as ae::AEGP_StreamType)
                {
                    value.three_d
                } else {
                    log::note(
                        "position type",
                        &format!("{index} {frame}"),
                        when,
                        position,
                        &ty.to_string(),
                    );
                    zeroed()
                };
                let data = format!(
                    "{x:.6} {y:.6} {z:.6} {position} {:.6} {:.6} {:.6}",
                    v.x, v.y, v.z
                );
                log::note(
                    "history",
                    &format!("{index} {frame}"),
                    when,
                    transform,
                    &data,
                );
            }
        }
    }
}

/// # Safety
/// The host supplies the pointers for each command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    output: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    _: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: each branch uses the corresponding command's callbacks.
    unsafe {
        let (i, o) = (&*input, &mut *output);
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => {
                o.my_version = 1 << 19;
                o.out_flags = ae::PF_OutFlag_WIDE_TIME_INPUT as _;
                o.out_flags2 =
                    (ae::PF_OutFlag2_SUPPORTS_SMART_RENDER | ae::PF_OutFlag2_I_USE_3D_LIGHTS) as _;
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                let mut def: ae::PF_ParamDef = zeroed();
                def.uu.id = 1;
                def.param_type = ae::PF_Param_SLIDER as _;
                for (to, from) in def.name_do_not_use_directly.iter_mut().zip(b"Amount") {
                    *to = *from as _;
                }
                let slider = &mut def.u.sd;
                (slider.valid_max, slider.slider_max) = (1000, 1000);
                o.num_params = 2;
                return i.inter.add_param.unwrap()(i.effect_ref, -1, &mut def);
            }
            c if c == ae::PF_Cmd_SMART_PRE_RENDER as u32 => {
                let x = &*extra.cast::<ae::PF_PreRenderExtra>();
                let mut result: ae::PF_CheckoutResult = zeroed();
                let e = (*x.cb).checkout_layer.unwrap()(
                    i.effect_ref,
                    0,
                    0,
                    &(*x.input).output_request,
                    i.current_time,
                    i.time_step,
                    i.time_scale,
                    &mut result,
                );
                if e != 0 {
                    return e;
                }
                (*x.output).result_rect = result.result_rect;
                (*x.output).max_result_rect = result.max_result_rect;
            }
            c if c == ae::PF_Cmd_SMART_RENDER as u32 => {
                history(i);
                let x = &*extra.cast::<ae::PF_SmartRenderExtra>();
                let (mut a, mut b) = (ptr::null_mut(), ptr::null_mut());
                let e = (*x.cb).checkout_layer_pixels.unwrap()(i.effect_ref, 0, &mut a);
                if e != 0 {
                    return e;
                }
                let e = (*x.cb).checkout_output.unwrap()(i.effect_ref, &mut b);
                if e != 0 {
                    return e;
                }
                let none = ptr::null_mut();
                return (*i.utils).copy.unwrap()(i.effect_ref, a, b, none, none);
            }
            _ => {}
        }
    }
    0
}
