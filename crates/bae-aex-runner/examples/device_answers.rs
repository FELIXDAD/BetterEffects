//! Device enumeration only. Never persist handles or issue commands on them.
use after_effects_sys as ae;
use std::ffi::c_void;
use std::ptr::null;

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

unsafe fn ask(i: &ae::PF_InData) {
    // SAFETY: a live instance, a suite acquired by its public name/version,
    // initialized output records, and only indices the host reported.
    unsafe {
        let basic = &*i.pica_basicP;
        let name = ae::kPFGPUDeviceSuite.as_ptr().cast();
        let version = ae::kPFGPUDeviceSuiteVersion1 as _;
        let mut table = null();
        let err = basic.AcquireSuite.unwrap()(name, version, &mut table);
        log::note("AcquireSuite", "GPU device", "render", err, "");
        if err != 0 || table.is_null() {
            return;
        }
        let suite = &*table.cast::<ae::PF_GPUDeviceSuite1>();
        let mut count = 0;
        let err = suite.GetDeviceCount.unwrap()(i.effect_ref, &mut count);
        log::note("GetDeviceCount", "all", "render", err, &count.to_string());
        if err == 0 {
            for index in 0..count {
                let mut d: ae::PF_GPUDeviceInfo = std::mem::zeroed();
                let err = suite.GetDeviceInfo.unwrap()(i.effect_ref, index, &mut d);
                let summary = if err == 0 {
                    format!(
                        "framework={} compatible={} platform={} device={} context={} queue={} gl_context={} gl_device={}",
                        d.device_framework,
                        d.compatibleB,
                        !d.platformPV.is_null(),
                        !d.devicePV.is_null(),
                        !d.contextPV.is_null(),
                        !d.command_queuePV.is_null(),
                        !d.offscreen_opengl_contextPV.is_null(),
                        !d.offscreen_opengl_devicePV.is_null()
                    )
                } else {
                    String::new()
                };
                log::note("GetDeviceInfo", &index.to_string(), "render", err, &summary);
            }
        }
        basic.ReleaseSuite.unwrap()(name, version);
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
            (*out).num_params = 1;
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            if log::first("device") {
                ask(i);
            }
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
