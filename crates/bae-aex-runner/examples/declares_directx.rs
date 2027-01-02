//! A float SmartFX effect that can accept DirectX. Its flag decides whether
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
            let selected = (*pre.input).what_gpu as i64;
            if (selected == ae::PF_GPU_Framework_DIRECTX as i64
                || selected == ae::PF_GPU_Framework_OPENCL as i64)
                && std::env::var_os("BAE_TEST_FRAME_ON_GPU").is_some()
            {
                (*pre.output).flags = ae::PF_RenderOutputFlag_GPU_RENDER_POSSIBLE as _;
            }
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
                if std::env::var_os("BAE_TEST_ACCEPT_DIRECTX").is_some() {
                    (*out).out_flags2 = ae::PF_OutFlag2_SUPPORTS_GPU_RENDER_F32 as _;
                    (*setup.output).gpu_data = (&raw const TOKEN).cast_mut().cast();
                    return 0;
                }
            }
            if (*setup.input).what_gpu as i64 == ae::PF_GPU_Framework_OPENCL as i64 {
                eprintln!("offered OpenCL");
                if std::env::var_os("BAE_TEST_ACCEPT_OPENCL").is_some() {
                    (*out).out_flags2 = ae::PF_OutFlag2_SUPPORTS_GPU_RENDER_F32 as _;
                    (*setup.output).gpu_data = (&raw const TOKEN).cast_mut().cast();
                    return 0;
                }
            }
            if (*setup.input).what_gpu as i64 == ae::PF_GPU_Framework_METAL as i64 {
                eprintln!("declined Metal");
            }
            (*out).out_flags2 = 0;
        } else if cmd as i64 == ae::PF_Cmd_SMART_RENDER_GPU as i64 {
            let smart = &*extra.cast::<ae::PF_SmartRenderExtra>();
            let which = &*smart.input;
            let cl = which.what_gpu as i64 == ae::PF_GPU_Framework_OPENCL as i64;
            if (!cl && which.what_gpu as i64 != ae::PF_GPU_Framework_DIRECTX as i64)
                || which.device_index != 0
                || which.gpu_data != (&raw const TOKEN).cast()
            {
                return 1;
            }
            let mut output = std::ptr::null_mut();
            let err = (*smart.cb).checkout_output.unwrap()((*input).effect_ref, &mut output);
            if err != 0 || output.is_null() || (*output).data.is_null() {
                return 1;
            }
            if !check_world(&*input, output, which.what_gpu, cl) {
                return 1;
            }
            eprintln!("rendered on {}", if cl { "OpenCL" } else { "DirectX" });
        } else if cmd as i64 == ae::PF_Cmd_SMART_RENDER as i64 {
            eprintln!("rendered on CPU");
        }
    }
    0
}

static TOKEN: u8 = 0;

/// Ask the public suite for the real output allocation and device handles.
/// Do not dereference an opaque GPU pointer as CPU memory.
unsafe fn check_world(
    input: &ae::PF_InData,
    world: *mut ae::PF_EffectWorld,
    framework: ae::PF_GPU_Framework,
    cl: bool,
) -> bool {
    // SAFETY: the suite is acquired by its typed name and version and is
    // released before the Smart Render call finishes.
    unsafe {
        let basic = &*input.pica_basicP;
        let name = ae::kPFGPUDeviceSuite.as_ptr().cast();
        let version = ae::kPFGPUDeviceSuiteVersion1 as _;
        let mut table = std::ptr::null();
        if basic.AcquireSuite.unwrap()(name, version, &mut table) != 0 || table.is_null() {
            return false;
        }
        let suite = &*table.cast::<ae::PF_GPUDeviceSuite1>();
        let mut info: ae::PF_GPUDeviceInfo = std::mem::zeroed();
        let mut data = std::ptr::null_mut();
        let mut size = 0;
        let ok = suite.GetDeviceInfo.unwrap()(input.effect_ref, 0, &mut info) == 0
            && info.device_framework == framework
            && info.compatibleB != 0
            && !info.devicePV.is_null()
            && !info.command_queuePV.is_null()
            && suite.GetGPUWorldData.unwrap()(input.effect_ref, world, &mut data) == 0
            && !data.is_null()
            && data == (*world).data.cast()
            && suite.GetGPUWorldSize.unwrap()(input.effect_ref, world, &mut size) == 0
            && size >= 16
            && (!cl
                || (!info.platformPV.is_null()
                    && !info.contextPV.is_null()
                    && pixel(info.command_queuePV, data)));
        basic.ReleaseSuite.unwrap()(name, version);
        ok
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
unsafe fn pixel(_: *mut c_void, _: *mut c_void) -> bool {
    false
}

#[cfg(any(windows, target_os = "linux"))]
unsafe fn pixel(queue: *mut c_void, buffer: *mut c_void) -> bool {
    type Ptr = *mut c_void;
    type Transfer<T> =
        unsafe extern "system" fn(Ptr, Ptr, u32, usize, usize, T, u32, *const Ptr, *mut Ptr) -> i32;
    // SAFETY: an OpenCL device supplied its command queue and an output cl_mem
    // of at least 16 bytes. Both transfers are blocking and use one BGRA pixel.
    unsafe {
        #[cfg(windows)]
        let lib = libloading::os::windows::Library::load_with_flags(
            "OpenCL.dll",
            windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .map(libloading::Library::from);
        #[cfg(target_os = "linux")]
        let lib = libloading::Library::new("libOpenCL.so.1");
        let Ok(lib) = lib else { return false };
        let Ok(write) = lib.get::<Transfer<*const c_void>>(b"clEnqueueWriteBuffer") else {
            return false;
        };
        let Ok(read) = lib.get::<Transfer<Ptr>>(b"clEnqueueReadBuffer") else {
            return false;
        };
        let source = [0.25f32, 0.5, 0.75, 1.0];
        let mut returned = [0.0f32; 4];
        let (none, out) = (std::ptr::null(), std::ptr::null_mut());
        write(
            queue,
            buffer,
            1,
            0,
            16,
            source.as_ptr().cast(),
            0,
            none,
            out,
        ) == 0
            && read(
                queue,
                buffer,
                1,
                0,
                16,
                returned.as_mut_ptr().cast(),
                0,
                none,
                out,
            ) == 0
            && source == returned
    }
}
