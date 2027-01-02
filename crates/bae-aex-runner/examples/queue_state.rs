//! An effect that reads the queue state before requesting pixels and while drawing.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::{ffi::c_void, mem::zeroed, ptr};

unsafe fn query(i: &ae::PF_InData, when: &str) -> i32 {
    let name = ae::kAEGPRenderQueueSuite.as_ptr().cast();
    let version = ae::kAEGPRenderQueueSuiteVersion1 as i32;
    let mut table = ptr::null();
    let mut state = 9;
    log::at("AEGP_GetRenderQueueState");
    // SAFETY: the suite lives from acquisition to release for this command.
    let code = unsafe {
        let basic = &*i.pica_basicP;
        let error = basic.AcquireSuite.unwrap()(name, version, &mut table);
        if error != 0 || table.is_null() {
            return if error == 0 { 1 } else { error };
        }
        let queue = &*table.cast::<ae::AEGP_RenderQueueSuite1>();
        let error = queue.AEGP_GetRenderQueueState.unwrap()(&mut state);
        basic.ReleaseSuite.unwrap()(name, version);
        error
    };
    log::note(
        "AEGP Render Queue Suite",
        "AEGP_GetRenderQueueState",
        when,
        code,
        &format!("state {state} at {}/{}", i.current_time, i.time_scale),
    );
    code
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
                o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as _;
                query(i, "GLOBAL_SETUP");
            }
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => {
                o.num_params = 1;
                query(i, "PARAMS_SETUP");
            }
            c if c == ae::PF_Cmd_SMART_PRE_RENDER as u32 => {
                let code = query(i, "SMART_PRE_RENDER");
                if code != 0 && std::env::var_os("BAE_QUEUE_STRICT").is_some() {
                    return code;
                }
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
                let code = query(i, "SMART_RENDER");
                if code != 0 && std::env::var_os("BAE_QUEUE_STRICT").is_some() {
                    return code;
                }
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
