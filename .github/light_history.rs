#![allow(clippy::unnecessary_cast, clippy::type_complexity)]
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
    let name = c"BAE Still Lights".as_ptr();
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
                ae::kAEGPCompSuite.as_ptr(),
                ae::kAEGPCompSuiteVersion12 as i32,
            ),
            (
                ae::kPFParamUtilsSuite.as_ptr(),
                ae::kPFParamUtilsSuiteVersion3 as i32,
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
            read_static(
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

// SAFETY: all suites and pointers belong to the current SMART_RENDER.
unsafe fn read_static(
    input: &ae::PF_InData,
    interface: &ae::AEGP_PFInterfaceSuite1,
    layers: &ae::AEGP_LayerSuite9,
    comps: &ae::AEGP_CompSuite12,
    params: &ae::PF_ParamUtilsSuite3,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DRAWS: AtomicUsize = AtomicUsize::new(0);
    static LAST: std::sync::Mutex<Vec<(i32, i32, [ae::A_long; 4])>> =
        std::sync::Mutex::new(Vec::new());
    let step = input.time_step.max(1);
    let at = input.current_time / step;
    let pass = DRAWS.fetch_add(1, Ordering::Relaxed);
    let id = format!("{} {at} {pass}", std::process::id());
    let note = |key: &str, err: i32, value: String| log::note("draw", key, &id, err, &value);
    let time = |v| ae::A_Time {
        value: v,
        scale: input.time_scale.max(1),
    };
    let now = time(input.current_time);
    let prev = time(input.current_time - step);
    let len = time(step);
    let seconds = |t: &ae::A_Time| f64::from(t.value) / f64::from(t.scale.max(1));
    note(
        "clock",
        0,
        format!(
            "{} {} {} {} {} {}",
            input.current_time,
            step,
            input.local_time_step,
            now.scale,
            input.shutter_angle,
            input.shutter_phase
        ),
    );
    // SAFETY: local values outlive their respective calls.
    unsafe {
        let (mut owner, mut comp, mut count) = (ptr::null_mut(), ptr::null_mut(), 0);
        if interface.AEGP_GetEffectLayer.unwrap()(input.effect_ref, &mut owner) != 0
            || owner.is_null()
            || layers.AEGP_GetLayerParentComp.unwrap()(owner, &mut comp) != 0
            || comp.is_null()
            || layers.AEGP_GetCompNumLayers.unwrap()(comp, &mut count) != 0
        {
            note("lookup", 1, String::new());
            return;
        }
        let (mut angle, mut phase, mut start, mut duration): (
            ae::A_Ratio,
            ae::A_Ratio,
            ae::A_Time,
            ae::A_Time,
        ) = zeroed();
        let mut flags = 0;
        let err = comps.AEGP_GetCompFlags.unwrap()(comp, &mut flags);
        note(
            "comp",
            err,
            format!(
                "{count} {}",
                flags as u32 & ae::AEGP_CompFlag_ENABLE_MOTION_BLUR as u32 != 0
            ),
        );
        let err = comps.AEGP_GetCompShutterAnglePhase.unwrap()(comp, &mut angle, &mut phase);
        note(
            "angle",
            err,
            format!("{}/{} {}/{}", angle.num, angle.den, phase.num, phase.den),
        );
        let err =
            comps.AEGP_GetCompShutterFrameRange.unwrap()(comp, &now, &mut start, &mut duration);
        note(
            "range",
            err,
            format!("{:.9} {:.9}", seconds(&start), seconds(&duration)),
        );
        let mut n = 0;
        let err = comps.AEGP_GetCompSuggestedMotionBlurSamples.unwrap()(comp, &mut n);
        note("samples", err, n.to_string());
        let err = comps.AEGP_GetCompMotionBlurAdaptiveSampleLimit.unwrap()(comp, &mut n);
        note("limit", err, n.to_string());
        for index in 0..count {
            let mut layer = ptr::null_mut();
            if layers.AEGP_GetCompLayerByIndex.unwrap()(comp, index, &mut layer) != 0
                || layer.is_null()
            {
                continue;
            }
            let mut f = 0;
            let err = layers.AEGP_GetLayerFlags.unwrap()(layer, &mut f);
            note(
                &format!("blur {index}"),
                err,
                (f as u32 & ae::AEGP_LayerFlag_MOTION_BLUR as u32 != 0).to_string(),
            );
            let mut draws = Vec::new();
            for t in [&prev, &now, &now] {
                let mut value = -1;
                let err = layers.AEGP_GetLayerDancingRandValue.unwrap()(layer, t, &mut value);
                draws.push((err, value));
            }
            note(
                &format!("random {index}"),
                draws.iter().map(|q| q.0).find(|e| *e != 0).unwrap_or(0),
                format!("{} {} {}", draws[0].1, draws[1].1, draws[2].1),
            );
            for (k, t) in [prev, start, now, time(now.value + step / 4)]
                .into_iter()
                .enumerate()
            {
                let mut matrix: ae::A_Matrix4 = zeroed();
                let err = layers.AEGP_GetLayerToWorldXform.unwrap()(layer, &t, &mut matrix);
                let [x, y, z, _] = matrix.mat[3];
                note(
                    &format!("world {index} {k}"),
                    err,
                    format!("{x:.4} {y:.4} {z:.4}"),
                );
            }
        }
        let mut scene = 0;
        for param in [1, 2, 3] {
            for (tag, t) in [("prev", prev), ("now", now)] {
                let mut def: ae::PF_ParamDef = zeroed();
                let e = input.inter.checkout_param.unwrap()(
                    input.effect_ref,
                    param,
                    t.value,
                    step,
                    t.scale,
                    &mut def,
                );
                let (mut amount, mut put) = (-1, -1);
                if e == 0 {
                    if def.param_type == ae::PF_Param_SLIDER {
                        amount = def.u.sd.value;
                    }
                    put = input.inter.checkin_param.unwrap()(input.effect_ref, &mut def);
                }
                if param == 3 {
                    scene = amount;
                }
                note(
                    &format!("value {param} {tag}"),
                    e,
                    format!("{amount} {put}"),
                );
            }
        }
        note("case", 0, scene.to_string());
        let mut saved = Vec::new();
        for index in [
            0,
            1,
            2,
            ae::PF_ParamIndex_CHECK_ALL,
            ae::PF_ParamIndex_CHECK_ALL_EXCEPT_LAYER_PARAMS,
        ] {
            let get = params.PF_GetCurrentState.unwrap();
            let cmp = params.PF_AreStatesIdentical.unwrap();
            let mut state: ae::PF_State = zeroed();
            let e = get(input.effect_ref, index, &now, &len, &mut state);
            note(&format!("current {index}"), e, String::new());
            if e != 0 {
                continue;
            }
            let twice = |t: ae::A_Time| ae::A_Time {
                value: t.value * 2,
                scale: t.scale * 2,
            };
            let (now2, len2) = (twice(now), twice(len));
            for (tag, a, d) in [
                ("same", &now as *const _, &len as *const _),
                ("prev", &prev, &len),
                ("equivalent", &now2, &len2),
                ("all", ptr::null(), ptr::null()),
            ] {
                let mut other: ae::PF_State = zeroed();
                let mut same = 9;
                let got = get(input.effect_ref, index, a, d, &mut other);
                let err = if got == 0 {
                    cmp(input.effect_ref, &state, &other, &mut same)
                } else {
                    got
                };
                note(&format!("compare {index} {tag}"), err, same.to_string());
            }
            let mut all: ae::PF_State = zeroed();
            if get(input.effect_ref, index, ptr::null(), ptr::null(), &mut all) == 0 {
                let key = scene * 1000 + at;
                let prior = LAST.lock().ok().and_then(|v| {
                    v.iter()
                        .rev()
                        .find(|(k, i, _)| *k == key - 1 && *i == index)
                        .copied()
                });
                if let Some((_, _, words)) = prior {
                    let before = ae::PF_State { reservedAL: words };
                    let mut same = 9;
                    let err = cmp(input.effect_ref, &all, &before, &mut same);
                    note(&format!("across {index}"), err, same.to_string());
                }
                saved.push((key, index, all.reservedAL));
            }
        }
        if let Ok(mut list) = LAST.lock() {
            list.extend(saved);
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
                o.out_flags =
                    (ae::PF_OutFlag_WIDE_TIME_INPUT | ae::PF_OutFlag_I_USE_SHUTTER_ANGLE) as _;
                o.out_flags2 =
                    (ae::PF_OutFlag2_SUPPORTS_SMART_RENDER | ae::PF_OutFlag2_I_USE_3D_LIGHTS) as _;
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                for (idx, name) in [b"Seed".as_slice(), b"Value".as_slice(), b"Case".as_slice()]
                    .into_iter()
                    .enumerate()
                {
                    let mut def: ae::PF_ParamDef = zeroed();
                    def.uu.id = (idx + 1) as _;
                    def.param_type = ae::PF_Param_SLIDER as _;
                    for (to, from) in def.name_do_not_use_directly.iter_mut().zip(name) {
                        *to = *from as _;
                    }
                    let slider = &mut def.u.sd;
                    (slider.valid_max, slider.slider_max) = (1000, 1000);
                    let err = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut def);
                    if err != 0 {
                        return err;
                    }
                }
                o.num_params = 4;
            }
            c if c == ae::PF_Cmd_SMART_PRE_RENDER as u32 => {
                log::note(
                    "pre",
                    "clock",
                    &i.current_time.to_string(),
                    0,
                    &format!(
                        "{} {} {} {} {} {}",
                        i.current_time,
                        i.time_step,
                        i.local_time_step,
                        i.time_scale,
                        i.shutter_angle,
                        i.shutter_phase
                    ),
                );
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
