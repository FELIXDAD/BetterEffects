//! Read ten milliseconds of the active item's mix through the legacy Item
//! suites and the Render suite. Encode the first stereo pair into each pixel.
#![allow(clippy::unnecessary_cast)]
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::ptr::{null, null_mut};

/// # Safety
/// The supplied basic suite and the item returned by the host are live.
unsafe fn samples(basic: &ae::SPBasicSuite) -> Option<[u8; 4]> {
    // SAFETY: each suite version is paired with its declared table. Each
    // successful checkout owns a fresh sound, locked only during the copy.
    unsafe {
        macro_rules! with_suite {
            ($suite:ty, $key:expr, $ver:expr, $name:ident, $body:expr) => {{
                let key = $key.as_ptr().cast();
                let mut at = null();
                if basic.AcquireSuite?(key, $ver as _, &mut at) != 0 || at.is_null() {
                    return None;
                }
                let $name = &*at.cast::<$suite>();
                let result = (|| $body)();
                basic.ReleaseSuite?(key, $ver as _);
                result
            }};
        }
        let start = ae::A_Time { value: 0, scale: 1 };
        let duration = ae::A_Time {
            value: 1,
            scale: 100,
        };
        let format = ae::AEGP_SoundDataFormat {
            sample_rateF: 48000.,
            encoding: ae::AEGP_SoundEncoding_FLOAT as _,
            bytes_per_sampleL: 4,
            num_channelsL: 2,
        };
        let mut item = null_mut();
        let mut first = None;
        with_suite!(ae::AEGP_SoundDataSuite1, ae::kAEGPSoundDataSuite, 1, s, {
            let mut check = |name, rc, h: ae::AEGP_SoundDataH| -> Option<()> {
                if rc != 0 || h.is_null() {
                    log::note(
                        "AEGP_RenderNewItemSoundData",
                        name,
                        "render",
                        rc,
                        "no sound",
                    );
                    return None;
                }
                let mut n = 0;
                let mut raw = null_mut();
                let mut fmt = format;
                let mut pair = None;
                if s.AEGP_GetSoundDataFormat?(h, &mut fmt) == 0
                    && fmt.num_channelsL == 2
                    && fmt.bytes_per_sampleL == 4
                    && fmt.encoding == format.encoding
                    && fmt.sample_rateF == 48000.
                    && s.AEGP_GetNumSamples?(h, &mut n) == 0
                    && n == 480
                    && s.AEGP_LockSoundDataSamples?(h, &mut raw) == 0
                {
                    if !raw.is_null() {
                        let data = std::slice::from_raw_parts(raw.cast::<f32>(), 960);
                        pair = Some([data[0], data[1], data[958], data[959]]);
                    }
                    s.AEGP_UnlockSoundDataSamples?(h);
                }
                let end = s.AEGP_DisposeSoundData?(h);
                log::note(
                    "AEGP_RenderNewItemSoundData",
                    name,
                    "render",
                    rc,
                    &format!("{n} {pair:?} dispose={end}"),
                );
                let values = pair?;
                let expected = *first.get_or_insert(values);
                (end == 0 && expected == values).then_some(())
            };
            macro_rules! item_suite {
                ($ty:ty,$v:expr) => {{
                    with_suite!($ty, ae::kAEGPItemSuite, $v, old, {
                        if old.AEGP_GetActiveItem?(&mut item) != 0 || item.is_null() {
                            return None;
                        }
                        let mut h = null_mut();
                        let rc = old.AEGP_RenderNewItemSoundData?(
                            item, &start, &duration, &format, &mut h,
                        );
                        check(stringify!($ty), rc, h)
                    })?;
                }};
            }
            // The first two layouts have PICA version numbers 3 and 4.
            item_suite!(ae::AEGP_ItemSuite1, 3);
            item_suite!(ae::AEGP_ItemSuite2, 4);
            with_suite!(
                ae::AEGP_RenderSuite5,
                ae::kAEGPRenderSuite,
                ae::kAEGPRenderSuiteVersion5,
                r,
                {
                    let mut h = null_mut();
                    let rc = r.AEGP_RenderNewItemSoundData?(
                        item,
                        &start,
                        &duration,
                        &format,
                        None,
                        null_mut(),
                        &mut h,
                    );
                    check("Render5", rc, h)
                }
            )
        })?;
        let [l, r, _, _] = first?;
        Some([255, (l * 128.) as u8, (r * 128.) as u8, 0])
    }
}

/// # Safety
/// Called by the host with the structures for each command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EffectMain(
    cmd: ae::PF_Cmd,
    input: *mut ae::PF_InData,
    output: *mut ae::PF_OutData,
    _: ae::PF_ParamList,
    dst: *mut ae::PF_LayerDef,
    _: *mut std::ffi::c_void,
) -> ae::PF_Err {
    // SAFETY: a conventional 8-bit effect writing only active row pixels.
    unsafe {
        match cmd as u32 {
            c if c == ae::PF_Cmd_GLOBAL_SETUP as u32 => (*output).my_version = 1 << 19,
            c if c == ae::PF_Cmd_PARAMS_SETUP as u32 => (*output).num_params = 1,
            c if c == ae::PF_Cmd_RENDER as u32 => {
                let pixel = samples(&*(*input).pica_basicP).unwrap_or([255, 0, 0, 255]);
                let dst = &mut *dst;
                for y in 0..dst.height as isize {
                    let row = dst
                        .data
                        .cast::<u8>()
                        .offset(y * dst.rowbytes as isize)
                        .cast::<[u8; 4]>();
                    std::slice::from_raw_parts_mut(row, dst.width as usize).fill(pixel);
                }
            }
            _ => {}
        }
    }
    0
}
