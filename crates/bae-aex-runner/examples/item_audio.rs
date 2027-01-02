//! Read ten milliseconds of the active item's mix through the legacy Item
//! suites and the Render suite. Encode the first stereo pair into each pixel.
#![allow(clippy::unnecessary_cast)]
#[path = "examiner/item_probe.rs"]
mod item_probe;
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::ptr::null_mut;

/// # Safety
/// The supplied basic suite and the item returned by the host are live.
unsafe fn probe(input: &ae::PF_InData) -> Option<[u8; 4]> {
    // SAFETY: each suite version is paired with its declared table. Each
    // successful checkout owns a fresh sound, locked only during the copy.
    unsafe {
        let basic = &*input.pica_basicP;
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
        item_probe::with_suite!(
            basic,
            ae::AEGP_SoundDataSuite1,
            ae::kAEGPSoundDataSuite,
            1,
            s,
            {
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
                        item_probe::with_suite!(basic, $ty, ae::kAEGPItemSuite, $v, old, {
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
                item_probe::with_suite!(
                    basic,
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
            }
        )?;
        let [l, r, _, _] = first?;
        Some([255, (l * 128.) as u8, (r * 128.) as u8, 0])
    }
}
