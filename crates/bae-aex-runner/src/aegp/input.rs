//! File input descriptions set by AEIO_InitInSpecFromFile. A spec is an
//! opaque number, valid through DisposeInSpec. The plug-in owns its options.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::{STUB_SLOTS, Stub, bad, by_name, fresh, ok, script};
use after_effects_sys as ae;
use bae_aex_host::ipc::{FileAlpha, FileInfo};

type Handle = ae::AEIO_InSpecH;
type Err = ae::A_Err;
type Options = *mut c_void;
const NAME: &[u8] = b"AEGP IO In Suite\0";

#[derive(Default)]
struct State {
    path: String,
    options: usize,
    sound: Sound,
    color: bae_aex_host::ipc::FileColor,
    assigned: Option<Vec<u8>>,
    // Keep an omitted field distinct from a reader explicitly writing zero.
    size: Option<[i32; 2]>,
    depth: Option<i16>,
    fps: Option<i32>,
    sequence_fps: i32,
    start: Option<(i32, u32)>,
    drop_frame: Option<u8>,
    aspect: Option<ae::A_Ratio>,
    fields: Option<ae::FIEL_Label>,
    duration: Option<(i32, u32)>,
    alpha: Option<FileAlpha>,
    data_bytes: Option<ae::AEIO_FileSize>,
}

#[derive(Default)]
struct Sound {
    rate: Option<f64>,
    encoding: Option<i16>,
    bytes: Option<i16>,
    channels: Option<i16>,
}

impl Sound {
    fn stereo_pcm(&self) -> bool {
        self.rate == Some(48_000.)
            && self.encoding == Some(ae::AEIO_E_SIGNED_PCM as i16)
            && self.bytes == Some(ae::AEIO_SS_2 as i16)
            && self.channels == Some(ae::AEIO_SndChannels_STEREO as i16)
    }
}

static LIVE: Mutex<BTreeMap<usize, State>> = Mutex::new(BTreeMap::new());

fn live() -> std::sync::MutexGuard<'static, BTreeMap<usize, State>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Spec(usize);

impl Spec {
    pub(crate) fn new(path: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        live().insert(
            id,
            State {
                path: path.into(),
                ..State::default()
            },
        );
        Self(id)
    }

    pub(crate) fn handle(&self) -> Handle {
        self.0 as Handle
    }

    pub(crate) fn take_color(&self) -> bae_aex_host::ipc::FileColor {
        let mut specs = live();
        let state = specs.get_mut(&self.0).unwrap();
        let mut color = std::mem::take(&mut state.color);
        if let Some(assigned) = state.assigned.take() {
            color.icc = assigned;
        }
        color
    }

    pub(crate) fn info(&self) -> FileInfo {
        let all = live();
        let state = &all[&self.0];
        FileInfo {
            size: state.size.unwrap_or_default(),
            depth: state.depth.unwrap_or_default(),
            fps: state.fps.unwrap_or_default(),
            sequence_fps: state.sequence_fps,
            native_start: state.start,
            drop_frame: state.drop_frame.map(|d| d != 0),
            duration: state.duration.unwrap_or_default(),
            alpha: state.alpha,
            aspect: state.aspect.map(|a| [a.num as u32, a.den]),
            fields: state.fields.map(|f| [f.type_, f.order]),
            stereo_pcm: state.sound.stereo_pcm(),
        }
    }
}

impl Drop for Spec {
    fn drop(&mut self) {
        live().remove(&self.0);
    }
}

fn update(h: Handle, f: impl FnOnce(&mut State)) -> Err {
    let mut all = live();
    let Some(state) = all.get_mut(&(h as usize)) else {
        return bad();
    };
    f(state);
    ok()
}

unsafe extern "C" fn dimensions(h: Handle, w: i32, height: i32) -> Err {
    update(h, |s| s.size = Some([w, height]))
}

fn scaled(n: i32, r: ae::A_Ratio) -> Option<i32> {
    if n <= 0 || r.num <= 0 || r.den == 0 {
        return None;
    }
    (n as u64 * r.num as u64)
        .div_ceil(u64::from(r.den))
        .try_into()
        .ok()
}

unsafe extern "C" fn get_dimensions(h: Handle, width: *mut i32, height: *mut i32) -> Err {
    // SAFETY: the two output slots have the same contract with no scaling.
    unsafe { rational(h, std::ptr::null(), width, height, std::ptr::null_mut()) }
}

unsafe extern "C" fn rational(
    h: Handle,
    ratio: *const ae::AEIO_RationalScale,
    width: *mut i32,
    height: *mut i32,
    bounds: *mut ae::A_Rect,
) -> Err {
    if width.is_null() && height.is_null() && bounds.is_null() {
        return bad();
    }
    // SAFETY: the reader lends an optional scale until the call returns.
    let scale = unsafe { ratio.as_ref() };
    let size = live().get(&(h as usize)).and_then(|s| s.size);
    let result = size.and_then(|[w, h]| match scale {
        None => Some([w, h]),
        Some(r) => Some([scaled(w, r.x)?, scaled(h, r.y)?]),
    });
    let [right, bottom] = result.unwrap_or_default();
    // SAFETY: each output is optional. Write the supplied slots separately,
    // clearing all of them on a bad scale or an expired spec.
    unsafe {
        if !width.is_null() {
            width.write(right);
        }
        if !height.is_null() {
            height.write(bottom);
        }
        if !bounds.is_null() {
            bounds.write(ae::A_Rect {
                left: 0,
                top: 0,
                right,
                bottom,
            });
        }
    }
    if result.is_some() { ok() } else { bad() }
}

macro_rules! getter {
    ($get:ident, $ty:ty, |$s:ident| $field:expr) => {
        unsafe extern "C" fn $get(h: Handle, out: *mut $ty) -> Err {
            // SAFETY: the caller supplies a writable slot for the suite type.
            let Some(out) = (unsafe { fresh(out) }) else {
                return bad();
            };
            let Some(value) = live().get(&(h as usize)).and_then(|$s| $field) else {
                return bad();
            };
            *out = value;
            ok()
        }
    };
}

getter!(aspect, ae::A_Ratio, |s| Some(
    s.aspect.unwrap_or(ae::A_Ratio { num: 1, den: 1 })
));
unsafe extern "C" fn set_aspect(h: Handle, ratio: *const ae::A_Ratio) -> Err {
    // SAFETY: the suite borrows one ratio for the duration of this call.
    let Some(&v) = (unsafe { ratio.as_ref() }) else {
        return bad();
    };
    if v.num <= 0 || v.den == 0 {
        return bad();
    }
    update(h, |s| s.aspect = Some(v))
}
getter!(fields, ae::FIEL_Label, |s| Some(
    s.fields.unwrap_or_else(super::progressive)
));
unsafe extern "C" fn set_fields(h: Handle, label: *const ae::FIEL_Label) -> Err {
    // SAFETY: copy the label, including its reserved fields.
    let Some(&v) = (unsafe { label.as_ref() }) else {
        return bad();
    };
    update(h, |s| s.fields = Some(v))
}

macro_rules! scalar {
    ($set:ident, $get:ident, $($field:ident).+, $ty:ty) => {
        unsafe extern "C" fn $set(h: Handle, value: $ty) -> Err {
            update(h, |s| s.$($field).+ = Some(value))
        }
        getter!($get, $ty, |s| s.$($field).+);
    };
}
scalar!(depth, get_depth, depth, i16);
scalar!(fps, get_fps, fps, i32);
scalar!(
    set_input_bytes,
    get_input_bytes,
    data_bytes,
    ae::AEIO_FileSize
);
scalar!(set_rate, get_rate, sound.rate, f64);
scalar!(set_encoding, get_encoding, sound.encoding, i16);
scalar!(set_bytes, get_bytes, sound.bytes, i16);
scalar!(set_input_channels, get_channels, sound.channels, i16);

unsafe extern "C" fn duration(h: Handle, time: *const ae::A_Time) -> Err {
    // SAFETY: the plug-in lends the time for this call.
    let Some(t) = (unsafe { time.as_ref() }) else {
        return bad();
    };
    update(h, |s| s.duration = Some((t.value, t.scale)))
}
getter!(get_duration, ae::A_Time, |s| s
    .duration
    .map(|(value, scale)| ae::A_Time { value, scale }));

unsafe extern "C" fn alpha(h: Handle, label: *const ae::AEIO_AlphaLabel) -> Err {
    // SAFETY: copy the packed label before returning to the plug-in.
    let Some(a) = (unsafe { label.as_ref() }) else {
        return bad();
    };
    update(h, |s| {
        s.alpha = Some(FileAlpha {
            version: a.version,
            flags: a.flags,
            color: [a.red, a.green, a.blue],
            kind: a.alpha,
        })
    })
}
getter!(get_alpha, ae::AEIO_AlphaLabel, |s| s.alpha.map(|a| {
    ae::AEIO_AlphaLabel {
        version: a.version,
        flags: a.flags,
        red: a.color[0],
        green: a.color[1],
        blue: a.color[2],
        alpha: a.kind,
    }
}));

unsafe extern "C" fn file(h: Handle, out: *mut ae::AEGP_MemHandle) -> Err {
    // SAFETY: the plug-in supplies a handle slot and will free the returned block.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    update(h, |s| *out = script::utf16_handle(&s.path))
}

unsafe extern "C" fn set(h: Handle, options: Options, old: *mut Options) -> Err {
    // SAFETY: old receives the displaced handle. The runner never reads its bytes.
    let Some(old) = (unsafe { fresh(old) }) else {
        return bad();
    };
    update(h, |s| {
        *old = std::mem::replace(&mut s.options, options as usize) as Options
    })
}

unsafe extern "C" fn input_options(h: Handle, out: *mut Options) -> Err {
    // SAFETY: the plug-in supplies a writable slot for the borrowed handle.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    update(h, |s| *out = s.options as Options)
}

getter!(start, ae::A_Time, |s| Some(
    s.start
        .map_or(ae::A_Time { value: 0, scale: 1 }, |(value, scale)| {
            ae::A_Time { value, scale }
        })
));
unsafe extern "C" fn set_start(h: Handle, time: *const ae::A_Time) -> Err {
    // SAFETY: copy the borrowed fraction before returning.
    let Some(&v) = (unsafe { time.as_ref() }) else {
        return bad();
    };
    if v.scale == 0 {
        return bad();
    }
    update(h, |s| s.start = Some((v.value, v.scale)))
}
unsafe extern "C" fn clear_start(h: Handle) -> Err {
    update(h, |s| s.start = None)
}
getter!(drop_frame, u8, |s| Some(s.drop_frame.unwrap_or_default()));
unsafe extern "C" fn set_drop_frame(h: Handle, value: u8) -> Err {
    update(h, |s| s.drop_frame = Some(u8::from(value != 0)))
}

unsafe extern "C" fn embedded(
    h: Handle,
    profile: ae::AEGP_ConstColorProfileP,
    desc: *const u16,
) -> Err {
    if profile.is_null() == desc.is_null() {
        return bad();
    }
    if profile.is_null() {
        // SAFETY: the module lends a terminated UTF-16 description.
        let Some(name) = (unsafe { super::idle::name(desc.cast(), true) }) else {
            return bad();
        };
        if name.is_empty() {
            return bad();
        }
        update(h, |s| {
            s.color.icc.clear();
            s.color.description = Some(name);
        })
    } else {
        let Some(bytes) = super::profiles::copy_rgb(profile) else {
            return bad();
        };
        update(h, |s| {
            s.color.icc = bytes;
            s.color.description = None;
        })
    }
}

unsafe extern "C" fn assigned(h: Handle, profile: ae::AEGP_ConstColorProfileP) -> Err {
    let Some(bytes) = super::profiles::copy_rgb(profile) else {
        return bad();
    };
    update(h, |s| s.assigned = Some(bytes))
}

fn set_codes(h: Handle, codes: [i32; 4], model: [i32; 3]) -> Err {
    if !codes.iter().all(|&c| (0..=255).contains(&c))
        || codes[3] > 1
        || !(1..=32).contains(&model[0])
    {
        return bad();
    }
    update(h, |s| {
        s.color.codes = Some(codes.map(|c| c as u8));
        s.color.model = Some(model);
    })
}

unsafe extern "C" fn cicp(
    h: Handle,
    p: i32,
    t: i32,
    m: i32,
    full: i32,
    depth: i32,
    rgb: u8,
) -> Err {
    set_codes(h, [p, t, m, full], [depth, i32::from(rgb != 0), 0])
}

unsafe extern "C" fn cicp2(
    h: Handle,
    p: i32,
    t: i32,
    m: i32,
    full: i32,
    depth: i32,
    model: i32,
    colorimetry: i32,
) -> Err {
    set_codes(h, [p, t, m, full], [depth, model, colorimetry])
}

unsafe extern "C" fn still_rate(h: Handle, value: i32) -> Err {
    if value < 0 {
        return bad();
    }
    update(h, |s| s.sequence_fps = value)
}

thread_local! {
    static AUXILIARY:std::cell::RefCell<Vec<(String,i32,i32)>>=const{std::cell::RefCell::new(Vec::new())};
}

pub(crate) fn take_auxiliary() -> Vec<(String, i32, i32)> {
    AUXILIARY.take()
}

unsafe extern "C" fn add_aux(ext: *const std::ffi::c_char, kind: i32, creator: i32) -> Err {
    if crate::general::starting_guest() {
        return ok();
    }
    if ext.is_null() {
        return bad();
    }
    // SAFETY: the suite borrows a terminated extension string.
    let bytes = unsafe { std::ffi::CStr::from_ptr(ext) }.to_bytes();
    let suffix = bytes.strip_prefix(b".").unwrap_or(bytes);
    if suffix.is_empty() || suffix.len() > 255 || !suffix.iter().all(u8::is_ascii_alphanumeric) {
        return bad();
    }
    let entry = (
        String::from_utf8_lossy(suffix).to_ascii_lowercase(),
        kind,
        creator,
    );
    AUXILIARY.with_borrow_mut(|entries| {
        if !entries.contains(&entry) {
            if entries.len() >= 1024 {
                return bad();
            }
            entries.push(entry);
        }
        ok()
    })
}

pub(super) fn suite(version: i32) -> Option<*const c_void> {
    static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());
    macro_rules! f {
        ($name:literal, $f:expr $(, $t:ty)*) => {
            ($name, slot!($f, unsafe extern "C" fn(Handle, $($t),*) -> Err))
        };
    }
    #[rustfmt::skip]
    let given = [
        f!("AEGP_GetInSpecOptionsHandle", input_options, *mut Options),
        f!("AEGP_SetInSpecOptionsHandle", set, Options, *mut Options),
        f!("AEGP_GetInSpecFilePath", file, *mut ae::AEGP_MemHandle),
        ("AEGP_AddAuxExtMap",slot!(add_aux,unsafe extern "C" fn(*const std::ffi::c_char,i32,i32)->Err)),
        f!("AEGP_GetInSpecHSF",aspect,*mut ae::A_Ratio),
        f!("AEGP_SetInSpecHSF",set_aspect,*const ae::A_Ratio),
        f!("AEGP_GetInSpecInterlaceLabel",fields,*mut ae::FIEL_Label),
        f!("AEGP_SetInSpecInterlaceLabel",set_fields,*const ae::FIEL_Label),
        f!("AEGP_InSpecGetRationalDimensions",rational,*const ae::AEIO_RationalScale,*mut i32,*mut i32,*mut ae::A_Rect),
        f!("AEGP_GetInSpecNativeFPS", get_fps, *mut i32),
        f!("AEGP_SetInSpecNativeFPS", fps, i32),
        f!("AEGP_GetInSpecNativeStartTime",start,*mut ae::A_Time),
        f!("AEGP_SetInSpecNativeStartTime",set_start,*const ae::A_Time),
        f!("AEGP_ClearInSpecNativeStartTime",clear_start),
        f!("AEGP_GetInSpecNativeDisplayDropFrame",drop_frame,*mut ae::A_Boolean),
        f!("AEGP_SetInSpecNativeDisplayDropFrame",set_drop_frame,ae::A_Boolean),
        f!("AEGP_SetInSpecEmbeddedColorProfile",embedded,ae::AEGP_ConstColorProfileP,*const u16),
        f!("AEGP_SetInSpecAssignedColorProfile",assigned,ae::AEGP_ConstColorProfileP),
        f!("AEGP_SetInSpecColorSpaceFromCICP",cicp,i32,i32,i32,i32,i32,u8),
        f!("AEGP_SetInSpecColorSpaceFromCICP2",cicp2,i32,i32,i32,i32,i32,i32,i32),
        f!("AEGP_SetInSpecStillSequenceNativeFPS", still_rate, i32),
        f!("AEGP_GetInSpecDepth", get_depth, *mut i16),
        f!("AEGP_SetInSpecDepth", depth, i16),
        f!("AEGP_GetInSpecSize", get_input_bytes, *mut ae::AEIO_FileSize),
        f!("AEGP_SetInSpecSize", set_input_bytes, ae::AEIO_FileSize),
        f!("AEGP_GetInSpecAlphaLabel", get_alpha, *mut ae::AEIO_AlphaLabel),
        f!("AEGP_SetInSpecAlphaLabel", alpha, *const ae::AEIO_AlphaLabel),
        f!("AEGP_GetInSpecDuration", get_duration, *mut ae::A_Time),
        f!("AEGP_SetInSpecDuration", duration, *const ae::A_Time),
        f!("AEGP_GetInSpecDimensions", get_dimensions, *mut i32, *mut i32),
        f!("AEGP_SetInSpecDimensions", dimensions, i32, i32),
        f!("AEGP_GetInSpecSoundRate", get_rate, *mut f64),
        f!("AEGP_SetInSpecSoundRate", set_rate, f64),
        f!("AEGP_GetInSpecSoundEncoding", get_encoding, *mut i16),
        f!("AEGP_SetInSpecSoundEncoding", set_encoding, i16),
        f!("AEGP_GetInSpecSoundSampleSize", get_bytes, *mut i16),
        f!("AEGP_SetInSpecSoundSampleSize", set_bytes, i16),
        f!("AEGP_GetInSpecSoundChannels", get_channels, *mut i16),
        f!("AEGP_SetInSpecSoundChannels", set_input_channels, i16),
    ];
    by_name(NAME, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_maps_are_local_to_startup_and_do_not_accept_paths() {
        // SAFETY: constant terminated strings or an intentionally absent input.
        unsafe {
            assert_eq!(add_aux(c".B3X".as_ptr(), 1, 2), 0);
            assert_eq!(add_aux(c"b3x".as_ptr(), 1, 2), 0);
            assert_ne!(add_aux(c"../x".as_ptr(), 1, 2), 0);
            assert_ne!(add_aux(std::ptr::null(), 1, 2), 0);
        }
        assert_eq!(take_auxiliary(), [("b3x".to_owned(), 1, 2)]);
        assert!(take_auxiliary().is_empty());
    }
    #[test]
    fn rational_bounds_allow_omitted_results_and_reject_bad_scales() {
        use std::ptr::{null, null_mut};
        let spec = Spec::new("one");
        let h = spec.handle();
        // SAFETY: typed arguments with one writable dimension or rectangle.
        unsafe {
            let io = &*suite(5).unwrap().cast::<ae::AEGP_IOInSuite4>();
            let get = io.AEGP_InSpecGetRationalDimensions.unwrap();
            let mut r = std::mem::zeroed();
            assert_eq!(dimensions(h, 65, 33), 0);
            assert_eq!(get(h, null(), null_mut(), null_mut(), &mut r), 0);
            assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 65, 33));
            let (mut width, bad_scale) = (
                99,
                ae::AEIO_RationalScale {
                    x: ae::A_Ratio { num: 1, den: 0 },
                    y: ae::A_Ratio { num: 1, den: 1 },
                },
            );
            assert_ne!(get(h, &bad_scale, &mut width, null_mut(), null_mut()), 0);
            assert_eq!(width, 0);
            let mut scale = ae::AEIO_RationalScale {
                x: ae::A_Ratio { num: 1, den: 2 },
                y: ae::A_Ratio { num: 1, den: 3 },
            };
            let mut height = 0;
            // AE 26.2.1: round up fractional pixel bounds on each axis.
            assert_eq!(get(h, &scale, &mut width, &mut height, &mut r), 0);
            assert_eq!((width, height), (33, 11));
            assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 33, 11));
            scale.x = ae::A_Ratio {
                num: i32::MAX,
                den: 1,
            };
            assert_ne!(get(h, &scale, &mut width, null_mut(), &mut r), 0);
            assert_eq!((width, r.right, r.bottom), (0, 0, 0));
            assert_ne!(get(h, null(), null_mut(), null_mut(), null_mut()), 0);
        }
    }

    #[test]
    fn still_rate_is_separate_from_movie_time_and_dies_with_the_spec() {
        let first = Spec::new("one");
        let later = Spec::new("two");
        let h = first.handle();
        // SAFETY: the suite is static. A disposed handle is tested by ID only.
        unsafe {
            let io = &*suite(8).unwrap().cast::<ae::AEGP_IOInSuite7>();
            let set = io.AEGP_SetInSpecStillSequenceNativeFPS.unwrap();
            assert_eq!(io.AEGP_SetInSpecNativeFPS.unwrap()(h, 24 << 16), 0);
            assert_eq!(set(h, 25 << 16), 0);
            assert_ne!(set(h, -1), 0);
            assert_eq!(first.info().fps, 24 << 16);
            assert_eq!(first.info().sequence_fps, 25 << 16);
            assert_eq!(later.info().sequence_fps, 0);
            let zero = ae::A_Time {
                value: 0,
                scale: 24,
            };
            assert_eq!(set_start(h, &zero), 0);
            assert_eq!(first.info().native_start, Some((0, 24)));
            assert_eq!(clear_start(h), 0);
            assert_eq!(first.info().native_start, None);
            assert_ne!(set_start(h, &ae::A_Time { value: 0, scale: 0 }), 0);
            assert_eq!(set_drop_frame(h, 1), 0);
            assert_eq!(first.info().drop_frame, Some(true));
            assert_eq!(later.info().drop_frame, None);
            drop(first);
            assert_ne!(set(h, 25 << 16), 0);
        }
    }

    #[test]
    fn image_readback_is_per_spec_in_all_four_input_suites() {
        use std::ptr::null_mut;
        let a = Spec::new("one.0001.b3f");
        let b = Spec::new("two.0001.b3f");
        let h = a.handle();
        let bytes = (1_u64 << 33) + 99;
        // SAFETY: each table is acquired at its declared version. All output
        // pointers refer to local variables or test a missing slot.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 8)
                .unwrap()
                .cast::<ae::AEGP_IOInSuite7>();
            let mut size = 17;
            assert_ne!(io.AEGP_GetInSpecSize.unwrap()(h, &mut size), 0);
            assert_eq!(size, 0);
            assert_eq!(io.AEGP_SetInSpecSize.unwrap()(h, bytes), 0);
            assert_eq!(io.AEGP_SetInSpecSize.unwrap()(b.handle(), 0), 0);
            assert_eq!(io.AEGP_SetInSpecNativeFPS.unwrap()(h, 1_571_293), 0);
            assert_eq!(io.AEGP_SetInSpecDepth.unwrap()(h, 32), 0);
            assert_eq!(io.AEGP_SetInSpecDimensions.unwrap()(h, 65, 33), 0);
            let t = ae::A_Time {
                value: 1001,
                scale: 24_000,
            };
            assert_eq!(io.AEGP_SetInSpecDuration.unwrap()(h, &t), 0);
            let label = ae::AEIO_AlphaLabel {
                version: 1,
                flags: 3,
                red: 48,
                green: 5,
                blue: 1,
                alpha: 1,
            };
            assert_eq!(io.AEGP_SetInSpecAlphaLabel.unwrap()(h, &label), 0);
            macro_rules! read {
                ($version:literal, $suite:ty) => {{
                    let s = &*crate::aegp::suite(NAME, $version).unwrap().cast::<$suite>();
                    let (mut depth, mut rate, mut side) = (0, 0, 0);
                    let mut time: ae::A_Time = std::mem::zeroed();
                    let mut alpha: ae::AEIO_AlphaLabel = std::mem::zeroed();
                    let dims = s.AEGP_GetInSpecDimensions.unwrap();
                    assert_eq!(dims(h, &mut side, null_mut()), 0);
                    assert_eq!(side, 65);
                    assert_eq!(dims(h, null_mut(), &mut side), 0);
                    assert_eq!(side, 33);
                    assert_eq!(s.AEGP_GetInSpecDepth.unwrap()(h, &mut depth), 0);
                    assert_eq!(s.AEGP_GetInSpecNativeFPS.unwrap()(h, &mut rate), 0);
                    assert_eq!(s.AEGP_GetInSpecDuration.unwrap()(h, &mut time), 0);
                    assert_eq!(s.AEGP_GetInSpecAlphaLabel.unwrap()(h, &mut alpha), 0);
                    assert_eq!(
                        (depth, rate, time.value, time.scale),
                        (32, 1_571_293, 1001, 24_000)
                    );
                    assert_eq!(
                        (
                            alpha.version,
                            alpha.flags,
                            alpha.red,
                            alpha.green,
                            alpha.blue,
                            alpha.alpha
                        ),
                        (1, 3, 48, 5, 1, 1)
                    );
                    assert_eq!(s.AEGP_GetInSpecSize.unwrap()(h, &mut size), 0);
                    assert_eq!(size, bytes);
                    assert_eq!(s.AEGP_GetInSpecSize.unwrap()(b.handle(), &mut size), 0);
                    assert_eq!(size, 0);
                }};
            }
            read!(5, ae::AEGP_IOInSuite4);
            read!(6, ae::AEGP_IOInSuite5);
            read!(7, ae::AEGP_IOInSuite6);
            read!(8, ae::AEGP_IOInSuite7);
            let depth = io.AEGP_GetInSpecDepth.unwrap();
            let mut bits = 1;
            assert_ne!(depth(b.handle(), &mut bits), 0);
            assert_eq!(bits, 0);
            assert_eq!(io.AEGP_SetInSpecDepth.unwrap()(h, 24), 0);
            assert_eq!(depth(h, &mut bits), 0);
            assert_eq!(bits, 24);
            assert_ne!(depth(h, null_mut()), 0);
            drop(a);
            assert_ne!(depth(h, &mut bits), 0);
            assert_eq!(bits, 0);
            assert_ne!(io.AEGP_SetInSpecSize.unwrap()(h, 8), 0);
        }
    }

    #[test]
    fn pulse_sound_fields_match_the_four_pairs_on_io_in_eight() {
        let spec = Spec::new("pulse.b3a");
        let h = spec.handle();
        // SAFETY: versions and signatures are those acquired by AudioMain.
        // The spec and the scalar output slots live through each call.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 8)
                .unwrap()
                .cast::<ae::AEGP_IOInSuite7>();
            macro_rules! field {
                ($set:ident, $get:ident, $expected:expr) => {{
                    let mut out = Default::default();
                    assert_eq!(io.$set.unwrap()(h, $expected), 0);
                    assert_eq!(io.$get.unwrap()(h, &mut out), 0);
                    assert_eq!(out, $expected);
                }};
            }
            field!(AEGP_SetInSpecSoundRate, AEGP_GetInSpecSoundRate, 48_000.);
            field!(AEGP_SetInSpecSoundEncoding, AEGP_GetInSpecSoundEncoding, 2);
            field!(
                AEGP_SetInSpecSoundSampleSize,
                AEGP_GetInSpecSoundSampleSize,
                2
            );
            assert!(!spec.info().stereo_pcm);
            field!(AEGP_SetInSpecSoundChannels, AEGP_GetInSpecSoundChannels, 2);
            assert!(spec.info().stereo_pcm);
            assert!(!Spec::new("silent.b3f").info().stereo_pcm);
            drop(spec);
            assert_ne!(io.AEGP_SetInSpecSoundRate.unwrap()(h, 48_000.), 0);
        }
    }

    #[test]
    fn options_belong_to_one_input_and_the_path_is_a_freeable_handle() {
        let path = "三帧/first.b3f";
        let left = Spec::new(path);
        let right = Spec::new("other.b3f");
        let (a, b) = (left.handle(), right.handle());
        // SAFETY: this is the v8 suite used by the examiner. Both specs are
        // live until drop, and the final call checks an opaque, expired ID.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 8)
                .unwrap()
                .cast::<ae::AEGP_IOInSuite7>();
            let mut slot = std::ptr::null_mut();
            let (set, get) = (
                io.AEGP_SetInSpecOptionsHandle.unwrap(),
                io.AEGP_GetInSpecOptionsHandle.unwrap(),
            );
            let mut byte = 0u8;
            let h = (&raw mut byte).cast();
            assert_eq!(set(a, h, &mut slot), 0);
            assert!(slot.is_null());
            assert_eq!(get(a, &mut slot), 0);
            assert_eq!(slot, h);
            assert_eq!(get(b, &mut slot), 0);
            assert!(slot.is_null());
            assert_eq!(set(a, std::ptr::null_mut(), &mut slot), 0);
            assert_eq!(slot, h);
            let mut file = std::ptr::null_mut();
            assert_eq!(io.AEGP_GetInSpecFilePath.unwrap()(a, &mut file), 0);
            let expected: Vec<_> = path
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_ne_bytes)
                .collect();
            assert_eq!(script::taken_block(file), expected);
            drop(left);
            assert_ne!(get(a, &mut slot), 0);
            assert!(slot.is_null());
        }
    }
}
