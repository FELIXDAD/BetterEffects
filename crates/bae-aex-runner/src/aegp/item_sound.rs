//! What a comp or a piece of footage sounds like, for a plug-in that asks in idle time or while
//! the user works with it (AEGP_RenderNewItemSoundData). BAE mixes it as it does for a file.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

use std::sync::atomic::{AtomicU32, Ordering};

use after_effects_sys as ae;

use super::{Stub, bad, draws, fresh, idle, locked, script, sounds};

type E = ae::A_Err;

/// No more at once than ten minutes.
const LONGEST: f64 = 600.0;

fn seconds(time: &ae::A_Time) -> f64 {
    f64::from(time.value) / f64::from(time.scale.max(1))
}

/// # Safety
/// The plug-in's pointers.
unsafe fn rendered(
    item: ae::AEGP_ItemH,
    start: *const ae::A_Time,
    duration: *const ae::A_Time,
    format: *const ae::AEGP_SoundDataFormat,
    out: *mut ae::AEGP_SoundDataH,
) -> E {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    // SAFETY: as the caller says.
    let asked = unsafe {
        (
            start.as_ref(),
            duration.as_ref(),
            format.as_ref(),
            fresh(out),
        )
    };
    let (Some(start), Some(duration), Some(format), Some(out)) = asked else {
        return bad();
    };
    let Some((id, _)) = script::item_of(item) else {
        return bad();
    };
    if start.scale == 0
        || duration.scale == 0
        || !format.sample_rateF.is_finite()
        || !(1.0..=384_000.0).contains(&format.sample_rateF)
        || !(0.0..=LONGEST).contains(&seconds(duration))
    {
        return bad();
    }
    let (start, duration) = (seconds(start), seconds(duration));
    let rate = format.sample_rateF.round() as u32;
    let count = (duration * f64::from(rate) + 1e-6).floor() as usize;
    if count > 1 << 25 {
        return bad();
    }
    if draws() {
        use bae_aex_host::ipc::SoundAsk;
        // SAFETY: this is the synchronous, command-local frame.
        let Some(frame) = (unsafe { super::frame_now() }) else {
            return locked();
        };
        let item = frame
            .comp_info
            .as_ref()
            .is_none_or(|c| c.id != id)
            .then_some(id);
        let ask = SoundAsk {
            item,
            param: SoundAsk::COMP,
            start: (start * f64::from(rate)).round() as i64,
            duration: count as i64,
            scale: rate,
            rate,
        };
        if let Some(index) = frame.sounds.iter().position(|s| s.ask == ask) {
            frame.heard[index] = true;
            if frame.sounds[index].samples != count as i64
                || frame.sounds[index].pcm.0.len() != count * 2
            {
                return bad();
            }
            return sounds::give(format, &frame.sounds[index].pcm.0, out);
        }
        if !frame.sounds_wanted.contains(&ask) {
            frame.sounds_wanted.push(ask);
        }
        // The frame is discarded and replayed with the requested mix. Do
        // not hand out a silent buffer as the result of a missing request.
        return locked();
    }
    let file = std::env::temp_dir().join(format!(
        "bae-sound-{}-{}",
        std::process::id(),
        NUMBER.fetch_add(1, Ordering::Relaxed)
    ));
    if std::fs::File::create_new(&file).is_err() {
        return bad();
    }
    let source = format!(
        "(function () {{ var o = {}; return o && o.__sound ? String(o.__sound({start}, {count}, \
         {rate}, {})) : ''; }})()",
        idle::comp_expr(id),
        idle::quoted(&file.to_string_lossy())
    );
    let said = idle::run(&source);
    let bytes = std::fs::read(&file);
    let _ = std::fs::remove_file(&file);
    match said {
        Err(code) => return code,
        Ok(n) if n.parse::<usize>() != Ok(count) => return bad(),
        _ => {}
    }
    let Ok(bytes) = bytes else { return bad() };
    if bytes.len() != count * 8 {
        return bad();
    }
    let (each, _) = bytes.as_chunks::<4>();
    let pcm: Vec<f32> = each.iter().map(|b| f32::from_le_bytes(*b)).collect();
    sounds::give(format, &pcm, out)
}

/// The Render suite's.
pub(super) unsafe extern "C" fn of_render_suite(
    item: ae::AEGP_ItemH,
    start: *const ae::A_Time,
    duration: *const ae::A_Time,
    format: *const ae::AEGP_SoundDataFormat,
    _: ae::AEGP_RenderSuiteCheckForCancel,
    _: ae::AEGP_CancelRefcon,
    out: *mut ae::AEGP_SoundDataH,
) -> E {
    // SAFETY: the plug-in's.
    unsafe { rendered(item, start, duration, format, out) }
}

/// The Item suite's, before there was that one.
pub(super) unsafe extern "C" fn of_item_suite(
    item: ae::AEGP_ItemH,
    start: *const ae::A_Time,
    duration: *const ae::A_Time,
    format: *const ae::AEGP_SoundDataFormat,
    out: *mut ae::AEGP_SoundDataH,
) -> E {
    // SAFETY: the plug-in's.
    unsafe { rendered(item, start, duration, format, out) }
}

pub(super) fn slot_of_render_suite() -> Stub {
    slot!(
        of_render_suite,
        unsafe extern "C" fn(
            ae::AEGP_ItemH,
            *const ae::A_Time,
            *const ae::A_Time,
            *const ae::AEGP_SoundDataFormat,
            ae::AEGP_RenderSuiteCheckForCancel,
            ae::AEGP_CancelRefcon,
            *mut ae::AEGP_SoundDataH,
        ) -> E
    )
}
