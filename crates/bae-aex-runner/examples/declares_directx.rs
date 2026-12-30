//! A float SmartFX effect that declines every device. Its flag decides whether
//! the host may even offer DirectX before rendering on the CPU. Also check
//! two layer parameters, with and without the track matte hint.

use std::ffi::c_void;

use after_effects_sys as ae;

/// # Safety
/// The host's pointers for their respective commands.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    out: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    _: *mut ae::PF_LayerDef,
    extra: *mut c_void,
) -> ae::PF_Err {
    // SAFETY: the setup output and the extra for each command are the host's.
    unsafe {
        if cmd as i64 == ae::PF_Cmd_GLOBAL_SETUP as i64 {
            let mut flags = ae::PF_OutFlag2_SUPPORTS_SMART_RENDER
                | ae::PF_OutFlag2_FLOAT_COLOR_AWARE
                | ae::PF_OutFlag2_SUPPORTS_GPU_RENDER_F32;
            if std::env::var_os("BAE_TEST_DIRECTX").is_some() {
                flags |= ae::PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING;
            }
            (*out).out_flags2 = flags as _;
            (*out).my_version = 1 << 19;
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            let i = &*input;
            for id in 1..=2 {
                let mut layer: ae::PF_ParamDef = std::mem::zeroed();
                layer.uu.id = id;
                layer.param_type = ae::PF_Param_LAYER as _;
                layer.u.ld.dephault = ae::PF_LayerDefault_MYSELF as _;
                layer.name_do_not_use_directly[0] = (b'A' + id as u8) as _;
                if id == 2 {
                    layer.flags = ae::PF_ParamFlag_LAYER_PARAM_IS_TRACKMATTE as _;
                }
                let err = i.inter.add_param.unwrap()(i.effect_ref, -1, &mut layer);
                if err != 0 {
                    return err;
                }
            }
            (*out).num_params = 3;
        } else if cmd as i64 == ae::PF_Cmd_SMART_PRE_RENDER as i64 {
            let i = &*input;
            let pre = &*extra.cast::<ae::PF_PreRenderExtra>();
            let request = &(*pre.input).output_request;
            for id in 1..=2 {
                let mut result = std::mem::zeroed();
                let err = (*pre.cb).checkout_layer.unwrap()(
                    i.effect_ref,
                    id,
                    id,
                    request,
                    i.current_time,
                    i.time_step,
                    i.time_scale,
                    &mut result,
                );
                eprintln!(
                    "layer {id} {err} {}x{} solid {}",
                    result.ref_width, result.ref_height, result.solid
                );
            }
            let rect = request.rect;
            (*pre.output).result_rect = rect;
            (*pre.output).max_result_rect = rect;
        } else if cmd as i64 == ae::PF_Cmd_GPU_DEVICE_SETUP as i64 {
            let setup = &*extra.cast::<ae::PF_GPUDeviceSetupExtra>();
            if (*setup.input).what_gpu as i64 == ae::PF_GPU_Framework_DIRECTX as i64 {
                eprintln!("offered DirectX");
            }
            (*out).out_flags2 = 0;
        } else if cmd as i64 == ae::PF_Cmd_SMART_RENDER as i64 {
            eprintln!("rendered on CPU");
        }
    }
    0
}
