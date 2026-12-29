//! Whether the system's decoder is there at all: it gets one small picture. A reader that takes
//! long may wait for a slow disk as well.

use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};
use std::sync::Arc;

use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString};
use objc2_core_media::{
    CMFormatDescription, CMSampleTimingInfo, CMTime,
    CMVideoFormatDescriptionCreateFromH264ParameterSets,
};
use objc2_core_video::CVImageBuffer;
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord,
    VTDecompressionSession, kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder,
    kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder,
};

use super::direct::sample_of;
use crate::silence::{Helper, System, Watch};

/// Whether macOS decodes `codec` with the hardware, where the computer has it.
pub(super) fn is_for_the_hardware(codec: &str) -> bool {
    matches!(codec, "h264" | "hevc" | "vp09" | "av01") || codec.starts_with("prores")
}

/// Whether the hardware answers within its limit; else the whole program knows after this. What
/// cannot be asked (a computer without such hardware) counts as there.
pub(super) fn is_there(system: &'static System) -> bool {
    let Ok(helper) = Helper::start() else {
        return true;
    };
    let watch = Arc::new(Watch::new(system, true));
    let asked = watch.clone();
    let came = helper.run(
        move || {
            decode(&asked, true);
        },
        || watch.quiet() < system.limit,
    );
    if came.is_none() {
        watch.give_up();
    }
    came.is_some()
}

/// 320 × 192 pixels of black in H.264: the parameter sets, and the picture with its length
/// before it, as in a movie.
const SEQUENCE: [u8; 26] = [
    0x67, 0x64, 0x00, 0x15, 0xac, 0x72, 0x04, 0x41, 0x41, 0x9b, 0x01, 0x10, 0x00, 0x00, 0x03, 0x00,
    0x10, 0x00, 0x00, 0x03, 0x03, 0xc0, 0xf1, 0x62, 0xd8, 0x46,
];
const PICTURE: [u8; 6] = [0x68, 0xe8, 0x43, 0x8f, 0x2c, 0x8b];
const BLACK: [u8; 59] = [
    0x00, 0x00, 0x00, 0x37, 0x65, 0x88, 0x81, 0x00, 0x04, 0xff, 0xfe, 0xf5, 0xb1, 0x7c, 0x0a, 0x6a,
    0xe9, 0xea, 0x31, 0x9b, 0x86, 0xa8, 0xc2, 0x46, 0x2b, 0xf0, 0xa9, 0xd7, 0xb1, 0x7c, 0x04, 0xff,
    0x1f, 0x00, 0x01, 0xff, 0xf7, 0x2d, 0xf3, 0x8b, 0xdd, 0x4c, 0xb7, 0x62, 0x80, 0x25, 0x40, 0x00,
    0x05, 0x40, 0x3c, 0x6d, 0x14, 0x12, 0x1a, 0x53, 0x88, 0xea, 0xe1,
];

unsafe extern "C-unwind" fn on_picture(
    watch: *mut c_void,
    _frame: *mut c_void,
    status: i32,
    _flags: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _pts: CMTime,
    _duration: CMTime,
) {
    // SAFETY: the `Watch` of `decode`, which waits for this callback.
    unsafe { &*watch.cast::<Watch>() }.given_back(status == 0 && !image.is_null());
}

/// Has the picture decoded, by the hardware or by the processor; `watch` sees what comes.
/// `None`: the computer cannot do it that way.
fn decode(watch: &Watch, hardware: bool) -> Option<()> {
    watch.hand_over();
    let passes = watch.passes();
    watch.given_back(false);
    if !passes {
        return None;
    }
    let sets = [
        NonNull::from(&SEQUENCE).cast::<u8>(),
        NonNull::from(&PICTURE).cast(),
    ];
    let sizes = [SEQUENCE.len(), PICTURE.len()];
    let mut format: *const CMFormatDescription = ptr::null();
    // SAFETY: two parameter sets with their sizes; `format` receives a +1 reference.
    let format = unsafe {
        CMVideoFormatDescriptionCreateFromH264ParameterSets(
            None,
            sets.len(),
            NonNull::from(&sets).cast(),
            NonNull::from(&sizes).cast(),
            4 as c_int,
            NonNull::from(&mut format),
        );
        CFRetained::from_raw(NonNull::new(format.cast_mut())?)
    };
    // SAFETY: CMTime construction.
    let time = |value| unsafe { CMTime::new(value, 30) };
    let timing = CMSampleTimingInfo {
        duration: time(1),
        presentationTimeStamp: time(0),
        decodeTimeStamp: time(0),
    };
    let fill = |bytes: &mut [u8]| {
        bytes.copy_from_slice(&BLACK);
        Ok(())
    };
    let sample = sample_of(&format, &timing, BLACK.len(), fill).ok()?;
    // SAFETY: extern CFStrings.
    let key = unsafe {
        match hardware {
            true => kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder,
            false => kVTVideoDecoderSpecification_EnableHardwareAcceleratedVideoDecoder,
        }
    };
    let which =
        CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[CFBoolean::new(hardware)]);
    let callback = VTDecompressionOutputCallbackRecord {
        decompressionOutputCallback: Some(on_picture),
        decompressionOutputRefCon: ptr::from_ref(watch).cast_mut().cast(),
    };
    let mut session: *mut VTDecompressionSession = ptr::null_mut();
    watch.hand_over();
    // SAFETY: a valid format; VideoToolbox copies the callback record; `session` receives a
    // +1 reference.
    let session = unsafe {
        VTDecompressionSession::create(
            None,
            &format,
            Some(which.as_opaque()),
            None,
            &callback,
            NonNull::from(&mut session),
        );
        NonNull::new(session).map(|session| CFRetained::from_raw(session))
    };
    watch.given_back(false);
    let session = session?;
    watch.hand_over();
    let mut info = VTDecodeInfoFlags(0);
    // SAFETY: a valid session and sample; the callback is over when the waiting is, and `watch`
    // outlives the session.
    unsafe {
        let flags = VTDecodeFrameFlags(0);
        if session.decode_frame(&sample, flags, ptr::null_mut(), &mut info) != 0 {
            watch.given_back(false);
        }
        session.wait_for_asynchronous_frames();
        session.invalidate();
    }
    Some(())
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use super::*;
    use crate::silence::tests::{Stuck, soon, system};

    /// Whether this computer decodes H.264 with hardware (a virtual one does not).
    pub(crate) fn has_hardware() -> bool {
        let watch = Watch::new(system(Duration::from_secs(5)), true);
        decode(&watch, true).is_some() && watch.answered()
    }

    /// The picture is one a decoder takes. (The processor's: test computers have no other.)
    #[test]
    fn the_picture_can_be_decoded() {
        let watch = Watch::new(system(Duration::from_secs(5)), false);
        assert_eq!(decode(&watch, false), Some(()));
        assert!(watch.answered());
        assert_eq!(watch.quiet(), Duration::ZERO, "nothing is left");
    }

    /// Only what does not come back is not there; and it says so to all.
    #[test]
    fn a_decoder_that_does_not_answer_is_not_there() {
        let system = system(Duration::from_millis(300));
        assert!(is_there(system));
        let stuck = Arc::<Stuck>::default();
        *system.stuck.lock() = Some(stuck.clone());
        std::thread::sleep(system.limit * 2);
        assert!(!is_there(system));
        assert!(system.is_silent());
        stuck.end(true);
        if has_hardware() {
            assert!(soon(|| !system.is_silent()));
        }
    }
}
