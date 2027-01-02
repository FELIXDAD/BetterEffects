//! Ask both sampling APIs. Do not dereference host-private fields.
use after_effects_sys as ae;
use std::ffi::c_void;
use std::ptr::null;

#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

type Bracket = unsafe extern "C" fn(
    ae::PF_ProgPtr,
    ae::PF_Quality,
    ae::PF_ModeFlags,
    *mut ae::PF_SampPB,
) -> ae::PF_Err;

unsafe fn run(
    i: &ae::PF_InData,
    src: *mut ae::PF_EffectWorld,
    api: &str,
    begin: Bracket,
    end: Bracket,
) {
    for allow in [0, 1] {
        let label = format!("{api} allow={allow}");
        let record = |p: &ae::PF_SampPB, stage: &str, err| {
            log::note(
                "PF_SampPB",
                &label,
                stage,
                err,
                &format!(
                    "edge={} async={} mask={} fcm={} fcd={}",
                    p.samp_behave,
                    p.allow_asynch,
                    !p.mask0.is_null(),
                    !p.fcm_table.is_null(),
                    !p.fcd_table.is_null()
                ),
            );
        };
        // SAFETY: this is an 8-bit effect. Source, results and block remain
        // live through end_sampling even when the host can defer work.
        unsafe {
            let mut p: ae::PF_SampPB = std::mem::zeroed();
            p.src = src;
            p.samp_behave = ae::PF_SampleEdgeBehav_ZERO as _;
            p.allow_asynch = allow;
            p.x_radius = 65536;
            p.y_radius = 65536;
            record(&p, "before", 0);
            let err = begin(i.effect_ref, i.quality, 0, &mut p);
            record(&p, "begin", err);
            if err != 0 {
                continue;
            }
            let mut pixels: [ae::PF_Pixel; 3] = std::mem::zeroed();
            let errors = [-65536, -32768, 0]
                .into_iter()
                .zip(&mut pixels)
                .map(|(x, pixel)| {
                    (*i.utils).subpixel_sample.unwrap()(i.effect_ref, x, 0, &p, pixel)
                })
                .collect::<Vec<_>>();
            let err = end(i.effect_ref, i.quality, 0, &mut p);
            record(&p, "end", err);
            if err == 0 {
                log::note(
                    "subpixel_sample",
                    &label,
                    "after end",
                    err,
                    &format!("errors={errors:?} alpha={:?}", pixels.map(|v| v.alpha)),
                );
            }
        }
    }
}

unsafe fn ask(i: &ae::PF_InData, src: *mut ae::PF_EffectWorld) {
    // SAFETY: acquired by name/version and released after the final call.
    unsafe {
        let u = &*i.utils;
        if let (Some(begin), Some(end)) = (u.begin_sampling, u.end_sampling) {
            run(i, src, "utils", begin, end);
        }
        let basic = &*i.pica_basicP;
        let name = ae::kPFBatchSamplingSuite.as_ptr().cast();
        let mut table = null();
        let err = basic.AcquireSuite.unwrap()(name, 1, &mut table);
        log::note("AcquireSuite", "batch sampling", "render", err, "");
        if err == 0 && !table.is_null() {
            let suite = &*table.cast::<ae::PF_BatchSamplingSuite1>();
            if let (Some(begin), Some(end)) = (suite.begin_sampling, suite.end_sampling) {
                run(i, src, "suite", begin, end);
            }
            basic.ReleaseSuite.unwrap()(name, 1);
        }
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
            if log::first("sample") {
                ask(i, &raw mut (**params).u.ld);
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
