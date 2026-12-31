//! Case 82: a frame of a comp containing a short test tone on a separate layer.
use crate::{Ask, call, project};
use after_effects_sys as ae;
use std::ptr::null_mut;

pub(super) unsafe fn ask(a: &Ask) {
    // SAFETY: ask only about the enclosing comp, release any returned sound in the same call.
    unsafe {
        let suites = (
            a.suite::<ae::AEGP_CompSuite11>(ae::kAEGPCompSuite, ae::kAEGPCompSuiteVersion11 as u32),
            a.suite::<ae::AEGP_RenderSuite5>(
                ae::kAEGPRenderSuite,
                ae::kAEGPRenderSuiteVersion5 as u32,
            ),
            a.suite::<ae::AEGP_SoundDataSuite1>(ae::kAEGPSoundDataSuite, 1),
        );
        let (Some(c), Some(r), Some(s)) = suites else {
            return;
        };
        let (mut item, mut sound) = (null_mut(), null_mut());
        let comp = project::comp(a);
        if comp.is_null() || call!(c, AEGP_GetItemFromComp(comp, &mut item)) != 0 || item.is_null()
        {
            return;
        }
        let start = ae::A_Time {
            value: 0,
            scale: 100,
        };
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
        let e = call!(
            r,
            AEGP_RenderNewItemSoundData(
                item,
                &start,
                &duration,
                &format,
                None,
                null_mut(),
                &mut sound
            )
        );
        let (mut count, mut first, mut samples) = (0, 0.0, null_mut());
        if e == 0 && !sound.is_null() {
            if call!(s, AEGP_GetNumSamples(sound, &mut count)) == 0
                && count > 0
                && call!(s, AEGP_LockSoundDataSamples(sound, &mut samples)) == 0
            {
                if !samples.is_null() {
                    first = samples.cast::<f32>().read_unaligned();
                }
                call!(s, AEGP_UnlockSoundDataSamples(sound));
            }
            call!(s, AEGP_DisposeSoundData(sound));
        }
        crate::log::note(
            "AEGP Render Suite",
            "AEGP_RenderNewItemSoundData",
            &a.when,
            e,
            &format!("{count} {first}"),
        );
    }
}
