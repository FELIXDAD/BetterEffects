//! Read the current layer's own source in a frame command. Encode source
//! depth, field order and high quality separation as RGB in the output.
#![allow(clippy::unnecessary_cast)]
#[path = "examiner/item_probe.rs"]
mod item_probe;
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;
use after_effects_sys as ae;
use std::ptr::null_mut;

/// # Safety
/// Called only during a render with the host's current effect reference.
unsafe fn probe(input: &ae::PF_InData) -> Option<[u8; 4]> {
    // SAFETY: the suite layouts correspond to their requested versions.
    // The effect, layer and source are borrowed only during this call.
    unsafe {
        let b = &*input.pica_basicP;
        let mut layer = null_mut();
        item_probe::with_suite!(
            b,
            ae::AEGP_PFInterfaceSuite1,
            ae::kAEGPPFInterfaceSuite,
            1,
            pf,
            {
                let rc = pf.AEGP_GetEffectLayer?(input.effect_ref, &mut layer);
                (rc == 0 && !layer.is_null()).then_some(())
            }
        )?;
        let mut item = null_mut();
        item_probe::with_suite!(
            b,
            ae::AEGP_LayerSuite9,
            ae::kAEGPLayerSuite,
            ae::kAEGPLayerSuiteVersion9,
            layers,
            {
                let rc = layers.AEGP_GetLayerSourceItem?(layer, &mut item);
                (rc == 0 && !item.is_null()).then_some(())
            }
        )?;
        item_probe::with_suite!(
            b,
            ae::AEGP_FootageSuite5,
            ae::kAEGPFootageSuite,
            ae::kAEGPFootageSuiteVersion5,
            footage,
            {
                let mut how: ae::AEGP_FootageInterp = std::mem::zeroed();
                let rc = footage.AEGP_GetFootageInterpretation?(item, 0, &mut how);
                let (depth, kind, order, quality) =
                    (how.depthL, how.il.type_, how.il.order, how.motion_dB);
                log::note(
                    "AEGP_GetFootageInterpretation",
                    "main",
                    "render",
                    rc,
                    &format!("depthL={depth} il={kind},{order} motion_dB={quality}"),
                );
                let fields = if kind as u32 != ae::FIEL_Type_INTERLACED as u32 {
                    0
                } else if order as u32 == ae::FIEL_Order_LOWER_FIRST as u32 {
                    2
                } else if order as u32 == ae::FIEL_Order_UPPER_FIRST as u32 {
                    1
                } else {
                    return None;
                };
                (rc == 0).then_some([255, depth as u8, fields, quality])
            }
        )
    }
}
