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
        // SAFETY: this is the 8-bit path. Source, results and block remain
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

/// A batch procedure is opaque. Query its availability only, never call it or
/// read through a host-owned table. Keep the world live until the closing bracket.
unsafe fn batch(
    i: &ae::PF_InData,
    src: *mut ae::PF_EffectWorld,
    suite: &ae::PF_BatchSamplingSuite1,
    deep: bool,
) -> Option<(&'static str, i32, String)> {
    let (begin, end) = (suite.begin_sampling?, suite.end_sampling?);
    let (name, get) = if deep {
        ("get_batch_func16", suite.get_batch_func16?)
    } else {
        ("get_batch_func", suite.get_batch_func?)
    };
    // SAFETY: null pointers and zero numeric defaults are valid for this input block.
    let mut params: ae::PF_SampPB = unsafe { std::mem::zeroed() };
    params.src = src;
    params.samp_behave = ae::PF_SampleEdgeBehav_ZERO as _;
    params.x_radius = 65536;
    params.y_radius = 65536;
    let mut sampler = std::ptr::null_mut();
    let state = |p: &ae::PF_SampPB| {
        [
            !p.mask0.is_null(),
            !p.fcm_table.is_null(),
            !p.fcd_table.is_null(),
        ]
    };
    // SAFETY: valid suite members and the current effect's own world; the
    // untyped result is observed only while the host's bracket is open.
    unsafe {
        let start = begin(i.effect_ref, i.quality, 0, &mut params);
        if start != 0 {
            return Some((name, start, "begin failed".into()));
        }
        let opened = state(&params);
        let err = get(i.effect_ref, i.quality, 0, &params, &mut sampler);
        let available = err == 0 && !sampler.is_null();
        let returned = state(&params);
        let finish = end(i.effect_ref, i.quality, 0, &mut params);
        let closed = state(&params);
        Some((
            name,
            err,
            format!(
                "present={available} begin={opened:?} lookup={returned:?} end={finish} {closed:?}"
            ),
        ))
    }
}

unsafe fn ask(i: &ae::PF_InData, src: *mut ae::PF_EffectWorld, deep: bool) {
    // SAFETY: acquired by name/version and released after the final call.
    unsafe {
        let Some(u) = i.utils.as_ref() else {
            return;
        };
        let depth = if deep { "16" } else { "8" };
        log::note(
            "utils",
            depth,
            "render",
            0,
            &format!(
                "begin={} end={} subpixel={} app={}",
                u.begin_sampling.is_some(),
                u.end_sampling.is_some(),
                u.subpixel_sample.is_some(),
                u.app.is_some()
            ),
        );
        if !deep
            && u.subpixel_sample.is_some()
            && let (Some(begin), Some(end)) = (u.begin_sampling, u.end_sampling)
        {
            run(i, src, "utils", begin, end);
        }
        let Some(basic) = i.pica_basicP.as_ref() else {
            return;
        };
        let (Some(acquire), Some(release)) = (basic.AcquireSuite, basic.ReleaseSuite) else {
            return;
        };
        let name = ae::kPFBatchSamplingSuite.as_ptr().cast();
        let mut table = null();
        let err = acquire(name, 1, &mut table);
        log::note(
            "AcquireSuite",
            "batch sampling",
            depth,
            err,
            if table.is_null() { "null" } else { "table" },
        );
        if err == 0 && !table.is_null() {
            let suite = &*table.cast::<ae::PF_BatchSamplingSuite1>();
            log::note(
                "batch slots",
                depth,
                "render",
                0,
                &format!(
                    "begin={} end={} get={} get16={}",
                    suite.begin_sampling.is_some(),
                    suite.end_sampling.is_some(),
                    suite.get_batch_func.is_some(),
                    suite.get_batch_func16.is_some()
                ),
            );
            if let Some((name, error, answer)) = batch(i, src, suite, deep) {
                log::note(name, "batch sampling", "render", error, &answer);
            }
            if !deep
                && u.subpixel_sample.is_some()
                && let (Some(begin), Some(end)) = (suite.begin_sampling, suite.end_sampling)
            {
                run(i, src, "suite", begin, end);
            }
            release(name, 1);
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
            (*out).out_flags = ae::PF_OutFlag_DEEP_COLOR_AWARE as _;
        } else if cmd as i64 == ae::PF_Cmd_PARAMS_SETUP as i64 {
            (*out).num_params = 1;
            let i = &*input;
            // The original Mac examiner already recorded these errors. Only
            // enable them in a comparison fixture or on the other platform.
            let platform = cfg!(windows)
                || log::folder()
                    .as_ref()
                    .is_some_and(|d| d.join("probe-platform").is_file());
            if platform && let Some(get) = i.utils.as_ref().and_then(|u| u.get_platform_data) {
                for (field, which) in [
                    ("RES_REFNUM", ae::PF_PlatData_RES_REFNUM),
                    ("SP_PLUG_REF", ae::PF_PlatData_SP_PLUG_REF),
                ] {
                    // Aligned for a resource number or an opaque reference. Only
                    // observe presence. Never follow or record a host address.
                    let mut output = [0usize; 2];
                    let error = get(i.effect_ref, which as _, output.as_mut_ptr().cast());
                    log::note(
                        "PF_PlatData",
                        field,
                        "setup",
                        error,
                        if output == [0; 2] { "empty" } else { "present" },
                    );
                }
            }
        } else if cmd as i64 == ae::PF_Cmd_RENDER as i64 {
            let i = &*input;
            let src = &raw mut (**params).u.ld;
            #[allow(clippy::unnecessary_cast)] // Flags are signed on Windows.
            let deep = (*src).world_flags as u32 & ae::PF_WorldFlag_DEEP as u32 != 0;
            if log::first(if deep { "sample16" } else { "sample8" }) {
                ask(i, src, deep);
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

#[test]
fn the_batch_probe_observes_availability_without_invoking_an_opaque_pointer() {
    unsafe extern "C" fn bracket(
        _: ae::PF_ProgPtr,
        _: ae::PF_Quality,
        _: ae::PF_ModeFlags,
        _: *mut ae::PF_SampPB,
    ) -> i32 {
        0
    }
    unsafe extern "C" fn get(
        _: ae::PF_ProgPtr,
        _: ae::PF_Quality,
        _: ae::PF_ModeFlags,
        _: *const ae::PF_SampPB,
        out: *mut ae::PF_BatchSample16Func,
    ) -> i32 {
        // SAFETY: batch supplies a local output pointer. It never follows this address.
        unsafe { *out = std::ptr::dangling_mut() };
        0
    }
    let suite = ae::PF_BatchSamplingSuite1 {
        begin_sampling: Some(bracket),
        end_sampling: Some(bracket),
        get_batch_func: None,
        get_batch_func16: Some(get),
    };
    // SAFETY: the test callbacks ignore the effect and world. Only numeric
    // fields are read from this initialized input.
    unsafe {
        let input: ae::PF_InData = std::mem::zeroed();
        let mut world = std::mem::zeroed();
        assert!(batch(&input, &mut world, &suite, false).is_none());
        let (name, code, info) = batch(&input, &mut world, &suite, true).unwrap();
        assert_eq!((name, code), ("get_batch_func16", 0));
        assert!(info.starts_with("present=true "));
    }
}
