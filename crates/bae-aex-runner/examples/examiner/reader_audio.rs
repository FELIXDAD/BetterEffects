//! A second, independently packaged probe. The three video frames are
//! accompanied by six isolated PCM impulses per channel, no external audio.
use super::*;

/// # Safety
/// The test host supplies a live basic suite and the ID for this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn AudioMain(
    basic: *mut ae::SPBasicSuite,
    _: i32,
    _: i32,
    id: i32,
    _: *mut ae::AEGP_GlobalRefcon,
) -> i32 {
    event("AudioMain", "");
    // SAFETY: the suite remains live through registration.
    unsafe { register(basic, id, Probe::Pulse) }
}

pub(super) fn describe(info: &mut ae::AEIO_ModuleInfo, calls: &mut ae::AEIO_FunctionBlock4) {
    info.sig = i32::from_be_bytes(*b"B3au");
    info.name[..9].copy_from_slice(&b"BAE Pulse".map(|b| b as _));
    info.flags |= ae::AEIO_MFlag_AUDIO as u32;
    info.create_kind.type_ = info.sig;
    info.create_ext.extension = b"b3a".map(|b| b as _);
    info.read_kinds[0].mac = info.create_kind;
    info.read_kinds[1].ext = info.create_ext;
    calls.AEIO_InitInSpecFromFile = Some(open_audio);
    calls.AEIO_GetSound = Some(sound);
}

unsafe extern "C" fn open_audio(data: Basic, path: *const u16, spec: Spec) -> i32 {
    // SAFETY: the same spec and path as for the video probe. The host owns
    // the spec and all scalar outputs remain valid for the duration of a call.
    unsafe {
        let err = open(data, path, spec);
        if err != 0 {
            return err;
        }
        input(data, |io, _| {
            macro_rules! measure {
                ($set:ident, $get:ident, $value:expr) => {{
                    let value = $value;
                    log::at(stringify!($set));
                    let err = io.$set.unwrap()(spec, value);
                    log::note(
                        "AEGP IO In Suite",
                        stringify!($set),
                        "open",
                        err,
                        &value.to_string(),
                    );
                    if err != 0 {
                        return err;
                    }
                    let mut out = Default::default();
                    log::at(stringify!($get));
                    let err = io.$get.unwrap()(spec, &mut out);
                    log::note(
                        "AEGP IO In Suite",
                        stringify!($get),
                        "open",
                        err,
                        &out.to_string(),
                    );
                    if err != 0 {
                        return err;
                    }
                    if out != value {
                        return BAD;
                    }
                }};
            }
            measure!(AEGP_SetInSpecSoundRate, AEGP_GetInSpecSoundRate, 48_000.);
            measure!(
                AEGP_SetInSpecSoundEncoding,
                AEGP_GetInSpecSoundEncoding,
                ae::AEIO_E_SIGNED_PCM as i16
            );
            measure!(
                AEGP_SetInSpecSoundSampleSize,
                AEGP_GetInSpecSoundSampleSize,
                ae::AEIO_SS_2 as i16
            );
            measure!(
                AEGP_SetInSpecSoundChannels,
                AEGP_GetInSpecSoundChannels,
                ae::AEIO_SndChannels_STEREO as i16
            );
            0
        })
    }
}

// Each 24 fps video frame spans 2,000 stereo sample pairs. The markers
// distinguish boundaries, channel order and sign, even on a partial read.
fn pair(i: u64) -> [i16; 2] {
    if i >= 6_000 {
        return [0; 2];
    }
    let level = (i / 2_000 + 1) as i16 * 4_096;
    match i % 2_000 {
        0 => [level, 0],
        1 => [0, -level],
        1_998 => [-level, 0],
        1_999 => [0, level],
        _ => [0; 2],
    }
}

unsafe extern "C" fn sound(
    _: Basic,
    _: Spec,
    quality: ae::AEIO_SndQuality,
    interrupt: *const ae::AEIO_InterruptFuncs,
    start: *const ae::A_Time,
    duration: *const ae::A_Time,
    first: u32,
    count: u32,
    out: *mut c_void,
) -> i32 {
    // SAFETY: optional times are borrowed. The caller supplies count
    // interleaved stereo pairs as described on this input.
    unsafe {
        let (start, duration) = (start.as_ref(), duration.as_ref());
        event(
            "GetSound",
            &format!(
                "{quality} {first}+{count} start={start:?} duration={duration:?} interrupt={}",
                !interrupt.is_null()
            ),
        );
        if count > 0 && out.is_null() {
            return BAD;
        }
        for i in 0..count {
            let value = pair(u64::from(first) + u64::from(i));
            out.cast::<[i16; 2]>()
                .add(i as usize)
                .write_unaligned(value);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_read_of_the_registered_audio_probe_crosses_a_video_boundary() {
        // SAFETY: zero descriptors have empty callback slots. The output has
        // one guard on either side, four stereo pairs in the middle.
        unsafe {
            let (mut info, mut calls) = std::mem::zeroed();
            describe(&mut info, &mut calls);
            let read = calls.AEIO_GetSound.expect("missing sound callback");
            let mut out = [[99i16; 2]; 6];
            let err = read(
                null_mut(),
                null_mut(),
                1,
                null(),
                null(),
                null(),
                1998,
                4,
                out.as_mut_ptr().add(1).cast(),
            );
            assert_eq!(err, 0);
            assert_eq!(
                out,
                [
                    [99; 2],
                    [-4096, 0],
                    [0, 4096],
                    [8192, 0],
                    [0, -8192],
                    [99; 2]
                ]
            );
            assert_eq!(pair(5_999), [0, 12_288]);
            assert_eq!(pair(6_000), [0, 0]);
        }
    }
}
