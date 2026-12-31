//! IO Out v7–9. Specs are opaque, process-local IDs, never plug-in pointers.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::{STUB_SLOTS, Stub, bad, by_name, fresh, ok, script};
use after_effects_sys as ae;
use bae_aex_host::ipc::{MovieAlpha, MovieTiming};

fn alpha_label(mode: MovieAlpha) -> ae::AEIO_AlphaLabel {
    let premul = mode != MovieAlpha::Straight;
    ae::AEIO_AlphaLabel {
        // AE 26.2.1 reports version zero for both RGB and RGB + Alpha.
        version: 0,
        flags: u32::from(premul),
        red: 0,
        green: 0,
        blue: 0,
        alpha: u8::from(premul),
    }
}

type Handle = ae::AEIO_OutSpecH;
type Err = ae::A_Err;
type Options = *mut c_void;
const NAME: &[u8] = b"AEGP IO Out Suite\0";

#[derive(Clone, Default, PartialEq)]
struct Sound {
    rate: f64,
    encoding: i16,
    bytes: i16,
    channels: i16,
}

impl From<bae_aex_host::ipc::MovieSound> for Sound {
    fn from(s: bae_aex_host::ipc::MovieSound) -> Self {
        Self {
            rate: s.rate.into(),
            encoding: s.encoding,
            bytes: s.bytes as _,
            channels: s.channels as _,
        }
    }
}

#[derive(Clone)]
struct State {
    duration: ae::A_Time,
    depth: i16,
    label: ae::AEIO_AlphaLabel,
    sound: Sound,
    path: String,
    size: [i32; 2],
    fps: i32,
    timing: MovieTiming,
    queue: Option<std::sync::Arc<bae_aex_host::ipc::MovieQueue>>,
    icc: Option<std::sync::Arc<[u8]>>,
    cicp: Option<[u8; 4]>,
    aspect: ae::A_Ratio,
    field: ae::FIEL_Label,
    poster: bae_model::Time,
    drop_frame: bool,
    options: usize,
}

fn live() -> std::sync::MutexGuard<'static, BTreeMap<usize, State>> {
    static SPECS: Mutex<BTreeMap<usize, State>> = Mutex::new(BTreeMap::new());
    SPECS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Spec(usize);

impl Spec {
    pub(crate) fn new(
        path: &str,
        size: [i32; 2],
        fps: i32,
        timing: MovieTiming,
        options: Options,
    ) -> Self {
        Self::insert(State {
            // B3ow sees 0/0 until a duration has been supplied.
            duration: ae::A_Time { value: 0, scale: 0 },
            sound: Sound::default(),
            depth: 24,
            label: alpha_label(MovieAlpha::Rgb),
            path: path.into(),
            size,
            fps,
            timing,
            aspect: ae::A_Ratio { num: 1, den: 1 },
            queue: None,
            icc: None,
            cicp: None,
            field: super::progressive(),
            poster: bae_model::Time::ZERO,
            drop_frame: false,
            options: options as usize,
        })
    }

    fn insert(state: State) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        live().insert(id, state);
        Self(id)
    }

    /// The second spec inherits negotiated fields but owns a new flat handle.
    pub(crate) fn render_copy(&self, options: Options) -> Self {
        let mut state = live()[&self.0].clone();
        state.options = options as usize;
        Self::insert(state)
    }

    pub(crate) fn set_sound(&self, s: bae_aex_host::ipc::MovieSound) {
        live().get_mut(&self.0).unwrap().sound = s.into();
    }

    pub(crate) fn layout(&self) -> Option<bae_aex_host::ipc::MovieSound> {
        let specs = live();
        let s = &specs[&self.0].sound;
        let layout = bae_aex_host::ipc::MovieSound {
            rate: s.rate as u32,
            bytes: s.bytes as u16,
            channels: s.channels as u16,
            encoding: s.encoding,
        };
        (s.rate == f64::from(layout.rate) && layout.len_for(1).is_some()).then_some(layout)
    }

    pub(crate) fn accepts(&self, s: bae_aex_host::ipc::MovieSound) -> bool {
        live()[&self.0].sound == s.into()
    }

    pub(crate) fn confirm(
        &self,
        queue: Option<bae_aex_host::ipc::MovieQueue>,
    ) -> Result<(), String> {
        if let Some(q) = queue {
            if q.index >= q.count || q.count > i32::MAX as usize || q.id > i64::MAX as u64 {
                return Err("invalid AEIO queue module".into());
            }
            live().get_mut(&self.0).unwrap().queue = Some(std::sync::Arc::new(q));
        }
        Ok(())
    }

    pub(crate) fn set_color(&self, cicp: Option<[u8; 4]>, icc: Vec<u8>) -> Result<(), String> {
        if icc.len() > 16 * 1024 * 1024 {
            return Err("oversized AEIO output profile".into());
        }
        let mut specs = live();
        let s = specs.get_mut(&self.0).unwrap();
        s.cicp = cicp;
        s.icc = (!icc.is_empty()).then(|| icc.into());
        Ok(())
    }

    pub(crate) fn set_picture(
        &self,
        picture: bae_aex_host::ipc::MoviePicture,
    ) -> Result<(), String> {
        let [num, den] = picture.aspect.unwrap_or([1, 1]);
        if num == 0 || num > i32::MAX as u32 || den == 0 {
            return Err("invalid AEIO pixel aspect ratio".into());
        }
        let mut specs = live();
        let s = specs.get_mut(&self.0).unwrap();
        s.aspect = ae::A_Ratio {
            num: num as i32,
            den,
        };
        s.poster = picture.poster;
        s.drop_frame = picture.drop_frame;
        Ok(())
    }

    pub(crate) fn set_alpha(&self, mode: MovieAlpha) {
        let mut specs = live();
        let s = specs.get_mut(&self.0).unwrap();
        s.depth = if mode == MovieAlpha::Rgb { 24 } else { 32 };
        s.label = alpha_label(mode);
    }

    pub(crate) fn matches_alpha(&self, mode: MovieAlpha) -> bool {
        let specs = live();
        let s = &specs[&self.0];
        if mode == MovieAlpha::Rgb {
            return s.depth == 24;
        }
        let label = alpha_label(mode);
        let got = s.label;
        s.depth == 32
            && got.alpha == label.alpha
            && got.flags == label.flags
            && (mode == MovieAlpha::Straight || [got.red, got.green, got.blue] == [0; 3])
    }

    pub(crate) fn handle(&self) -> Handle {
        self.0 as Handle
    }

    pub(crate) fn options(&self) -> Options {
        live()[&self.0].options as Options
    }

    /// The module might have freed its options without clearing the slot.
    pub(crate) fn live_options(&self) -> Option<Options> {
        let handle = self.options();
        script::live_block(handle.cast()).then_some(handle)
    }
}

impl Drop for Spec {
    fn drop(&mut self) {
        live().remove(&self.0);
    }
}

pub(crate) fn take_flat(handle: ae::AEIO_Handle) -> Result<Vec<u8>, String> {
    if handle.is_null() {
        return Ok(Vec::new());
    }
    script::take_flat(handle.cast())
        .filter(|data| data.len() <= 16 * 1024 * 1024)
        .ok_or_else(|| "invalid AEIO options block".into())
}

pub(crate) fn restore(bytes: Vec<u8>) -> Options {
    if bytes.is_empty() {
        std::ptr::null_mut()
    } else {
        script::new_block(bytes).cast()
    }
}

fn access(h: Handle, f: impl FnOnce(&mut State)) -> Err {
    let mut all = live();
    let Some(state) = all.get_mut(&(h as usize)) else {
        return bad();
    };
    f(state);
    ok()
}

unsafe extern "C" fn set(h: Handle, options: Options, old: *mut Options) -> Err {
    // SAFETY: the previous handle is optional and is returned to its owner.
    let old = unsafe { fresh(old) };
    access(h, |s| {
        let displaced = std::mem::replace(&mut s.options, options as usize);
        if let Some(old) = old {
            *old = displaced as Options;
        }
    })
}

unsafe extern "C" fn options(h: Handle, out: *mut Options) -> Err {
    // SAFETY: the module borrows the handle through a writable slot.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    access(h, |s| *out = s.options as Options)
}

unsafe extern "C" fn path(h: Handle, out: *mut ae::AEGP_MemHandle, reserved: *mut u8) -> Err {
    // SAFETY: the caller frees this independent handle. AE returns reserved=false.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    // SAFETY: if supplied, reserved is a writable boolean.
    unsafe { fresh(reserved) };
    access(h, |s| *out = script::utf16_handle(&s.path))
}

unsafe extern "C" fn dimensions(h: Handle, w: *mut i32, height: *mut i32) -> Err {
    // SAFETY: the caller supplies the two dimension outputs.
    let (Some(w), Some(height)) = (unsafe { (w.as_mut(), height.as_mut()) }) else {
        return bad();
    };
    access(h, |s| [*w, *height] = s.size)
}

macro_rules! getter {
    ($name:ident, $ty:ty, |$s:ident| $value:expr) => {
        getter!(checked $name, $ty, |$s| Some($value));
    };
    (checked $name:ident, $ty:ty, |$s:ident| $value:expr) => {
        unsafe extern "C" fn $name(h: Handle, out: *mut $ty) -> Err {
            // SAFETY: the caller supplies a writable slot of the exact suite type.
            let Some(out) = (unsafe { fresh(out) }) else {
                return bad();
            };
            let Some(value) = live().get(&(h as usize)).and_then(|$s| $value) else {
                return bad();
            };
            *out = value;
            ok()
        }
    };
}

macro_rules! sound_access {
    ($field:ident,$ty:ty,$setter:ident,$check:expr) => {
        getter!($field, $ty, |s| s.sound.$field);
        unsafe extern "C" fn $setter(h: Handle, v: $ty) -> Err {
            if !($check)(v) {
                return bad();
            }
            access(h, |s| s.sound.$field = v)
        }
    };
}
sound_access!(rate, f64, set_rate, |r| (1.0..=384000.0).contains(&r));
sound_access!(encoding, i16, set_encoding, |e| (1..=3).contains(&e));
sound_access!(bytes, i16, set_bytes, |b| matches!(b, 1 | 2 | 4));
sound_access!(channels, i16, set_channels, |c| matches!(c, 1 | 2));

getter!(fps, i32, |s| s.fps);
unsafe extern "C" fn set_fps(h: Handle, fps: i32) -> Err {
    if fps <= 0 {
        return bad();
    }
    access(h, |s| s.fps = fps)
}

getter!(aspect, ae::A_Ratio, |s| s.aspect);
unsafe extern "C" fn set_aspect(h: Handle, v: *const ae::A_Ratio) -> Err {
    // SAFETY: copy the caller's ratio; no references survive the callback.
    let Some(&v) = (unsafe { v.as_ref() }) else {
        return bad();
    };
    if v.num <= 0 || v.den == 0 {
        return bad();
    }
    access(h, |s| s.aspect = v)
}
getter!(field, ae::FIEL_Label, |s| s.field);
unsafe extern "C" fn set_field(h: Handle, v: *const ae::FIEL_Label) -> Err {
    // SAFETY: copy the entire label, including fields owned by the module.
    let Some(&v) = (unsafe { v.as_ref() }) else {
        return bad();
    };
    access(h, |s| s.field = v)
}
getter!(checked poster,ae::A_Time,|s|spec_time(i128::from(s.poster.0),bae_model::Time::FLICKS_PER_SECOND as u32));
getter!(drop_frame, ae::A_Boolean, |s| s.drop_frame.into());
// The queue currently exports progressive frames with pulldown disabled.
getter!(pull, ae::AEIO_Pulldown, |_s| ae::AEIO_Phase_NO_PULLDOWN
    as _);
unsafe extern "C" fn missing(h: Handle, out: *mut ae::A_Boolean) -> Err {
    // SAFETY: a null spec is explicitly allowed for this query only.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    if h.is_null() {
        *out = 1;
        return ok();
    }
    access(h, |_| *out = 0)
}
// Only movie writers receive an OutSpec, including for a one-frame movie.
getter!(movie_is_still, ae::A_Boolean, |_s| 0);
getter!(checked movie_first, i32, |s| i32::try_from(s.timing.first).ok());
getter!(checked movie_start, ae::A_Time, |s| movie_time(s.timing, s.timing.first));
getter!(checked movie_step, ae::A_Time, |s| movie_time(s.timing, 1));

fn movie_time(timing: MovieTiming, frame: i64) -> Option<ae::A_Time> {
    let rate = timing.rate;
    if rate.num == 0 || rate.den == 0 {
        return None;
    }
    spec_time(i128::from(frame) * i128::from(rate.den), rate.num)
}

fn spec_time(mut ticks: i128, mut scale: u32) -> Option<ae::A_Time> {
    // Keep the original time base whenever possible. Long NTSC exports
    // may still fit the ABI after cancelling a common factor.
    if i32::try_from(ticks).is_err() {
        let mut a = ticks.unsigned_abs();
        let mut b = u128::from(scale);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let factor = u32::try_from(a).ok()?;
        ticks /= i128::from(factor);
        scale /= factor;
    }
    Some(ae::A_Time {
        value: ticks.try_into().ok()?,
        scale,
    })
}

pub(super) fn queued(id: i64) -> Option<std::sync::Arc<bae_aex_host::ipc::MovieQueue>> {
    live()
        .values()
        .filter_map(|s| s.queue.as_ref())
        .find(|q| q.id == id as u64)
        .cloned()
}

unsafe extern "C" fn output_module(
    h: Handle,
    item: *mut ae::AEGP_RQItemRefH,
    module: *mut ae::AEGP_OutputModuleRefH,
) -> Err {
    // SAFETY: two distinct writable handles. An editor or stand-alone
    // export has no confirmed item and must not yield either reference.
    let (Some(item), Some(module)) = (unsafe { (fresh(item), fresh(module)) }) else {
        return bad();
    };
    let Some(queue) = live().get(&(h as usize)).and_then(|s| s.queue.clone()) else {
        return bad();
    };
    (*item, *module) = super::queue::references(queue.id as i64, queue.index);
    ok()
}

getter!(embed, ae::A_Boolean, |s| s.icc.is_some().into());

unsafe extern "C" fn profile(
    id: ae::AEGP_PluginID,
    h: Handle,
    out: *mut ae::AEGP_ColorProfileP,
) -> Err {
    // SAFETY: a writable handle slot; do not retain the plug-in's address.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    let Some(icc) = live().get(&(h as usize)).map(|s| s.icc.clone()) else {
        return bad();
    };
    let Some(icc) = icc else { return ok() };
    // SAFETY: the blob is pinned by our Arc and bounded in set_color. The
    // Color Settings suite creates a separate disposable profile each time.
    unsafe { super::profiles::from_icc(id, icc.len() as i32, icc.as_ptr().cast(), out) }
}

unsafe extern "C" fn codes(
    h: Handle,
    p: *mut i32,
    t: *mut i32,
    m: *mut i32,
    full: *mut i32,
    valid: *mut u8,
) -> Err {
    // SAFETY: the suite specifies five distinct writable scalar outputs.
    let (Some(p), Some(t), Some(m), Some(full), Some(valid)) =
        (unsafe { (fresh(p), fresh(t), fresh(m), fresh(full), fresh(valid)) })
    else {
        return bad();
    };
    access(h, |s| {
        if let Some([a, b, c, d]) = s.cicp {
            (*p, *t, *m, *full, *valid) = (a.into(), b.into(), c.into(), d.into(), 1);
        }
    })
}

getter!(depth, i16, |s| s.depth);
unsafe extern "C" fn set_depth(h: Handle, v: i16) -> Err {
    if !matches!(v, 24 | 32) {
        return bad();
    }
    access(h, |s| s.depth = v)
}
unsafe extern "C" fn set_alpha(h: Handle, label: *const ae::AEIO_AlphaLabel) -> Err {
    // SAFETY: copy the caller's packed label before returning.
    let Some(&v) = (unsafe { label.as_ref() }) else {
        return bad();
    };
    if v.alpha > 3 {
        return bad();
    }
    access(h, |s| s.label = v)
}
getter!(duration, ae::A_Time, |s| s.duration);
unsafe extern "C" fn set_duration(h: Handle, value: *const ae::A_Time) -> Err {
    // SAFETY: copy the borrowed time, including the unset 0/0 sentinel.
    let Some(&v) = (unsafe { value.as_ref() }) else {
        return bad();
    };
    if v.value < 0 || (v.scale == 0 && v.value != 0) {
        return bad();
    }
    access(h, |s| s.duration = v)
}
getter!(alpha, ae::AEIO_AlphaLabel, |s| s.label);

pub(super) fn suite(version: i32) -> Option<*const c_void> {
    static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());
    macro_rules! f {
        ($name:literal, $f:expr $(, $t:ty)*) => {
            ($name, slot!($f, unsafe extern "C" fn(Handle, $($t),*) -> Err))
        };
    }
    #[rustfmt::skip]
    let given = [
        f!("AEGP_GetOutSpecOptionsHandle", options, *mut Options),
        f!("AEGP_SetOutSpecOptionsHandle", set, Options, *mut Options),
        f!("AEGP_GetOutSpecFilePath", path, *mut ae::AEGP_MemHandle, *mut u8),
        f!("AEGP_GetOutSpecFPS", fps, *mut i32),
        f!("AEGP_SetOutSpecNativeFPS", set_fps, i32),
        f!("AEGP_GetOutSpecHSF", aspect, *mut ae::A_Ratio),
        f!("AEGP_SetOutSpecHSF", set_aspect, *const ae::A_Ratio),
        f!("AEGP_GetOutSpecInterlaceLabel", field, *mut ae::FIEL_Label),
        f!("AEGP_SetOutSpecInterlaceLabel", set_field, *const ae::FIEL_Label),
        f!("AEGP_GetOutSpecPosterTime", poster, *mut ae::A_Time),
        f!("AEGP_GetOutSpecIsDropFrame", drop_frame, *mut ae::A_Boolean),
        f!("AEGP_GetOutSpecPullDown", pull, *mut ae::AEIO_Pulldown),
        f!("AEGP_GetOutSpecIsMissing", missing, *mut ae::A_Boolean),
        f!("AEGP_GetOutSpecSoundRate", rate, *mut f64),
        f!("AEGP_SetOutSpecSoundRate", set_rate, f64),
        f!("AEGP_GetOutSpecSoundEncoding", encoding, *mut i16),
        f!("AEGP_SetOutSpecSoundEncoding", set_encoding, i16),
        f!("AEGP_GetOutSpecSoundSampleSize", bytes, *mut i16),
        f!("AEGP_SetOutSpecSoundSampleSize", set_bytes, i16),
        f!("AEGP_GetOutSpecSoundChannels", channels, *mut i16),
        f!("AEGP_SetOutSpecSoundChannels", set_channels, i16),
        f!("AEGP_GetOutSpecOutputModule",output_module,*mut ae::AEGP_RQItemRefH,*mut ae::AEGP_OutputModuleRefH),
        f!("AEGP_GetOutSpecShouldEmbedICCProfile",embed,*mut ae::A_Boolean),
        ("AEGP_GetNewOutSpecColorProfile", slot!(profile,unsafe extern "C" fn(ae::AEGP_PluginID,Handle,*mut ae::AEGP_ColorProfileP)->Err)),
        f!("AEGP_GetOutSpecColorSpaceAsCICPIfCompatible",codes,*mut i32,*mut i32,*mut i32,*mut i32,*mut u8),
        f!("AEGP_GetOutSpecDepth", depth, *mut i16),
        f!("AEGP_SetOutSpecDepth",set_depth,i16),
        f!("AEGP_SetOutSpecAlphaLabel",set_alpha,*const ae::AEIO_AlphaLabel),
        f!("AEGP_GetOutSpecAlphaLabel", alpha, *mut ae::AEIO_AlphaLabel),
        f!("AEGP_GetOutSpecDuration", duration, *mut ae::A_Time),
        f!("AEGP_SetOutSpecDuration", set_duration, *const ae::A_Time),
        f!("AEGP_GetOutSpecDimensions", dimensions, *mut i32, *mut i32),
        f!("AEGP_GetOutSpecIsStill", movie_is_still, *mut ae::A_Boolean),
        f!("AEGP_GetOutSpecStartFrame", movie_first, *mut i32),
        f!("AEGP_GetOutSpecStartTime", movie_start, *mut ae::A_Time),
        f!("AEGP_GetOutSpecFrameTime", movie_step, *mut ae::A_Time),
    ];
    by_name(NAME, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_model::FrameRate;
    use std::ptr::null_mut;

    #[test]
    fn only_a_confirmed_spec_provides_queue_references() {
        let spec = Spec::new(
            "temporary",
            [1; 2],
            24 << 16,
            MovieTiming {
                first: 0,
                rate: FrameRate::FPS_24,
            },
            null_mut(),
        );
        let (mut item, mut module) = (null_mut(), null_mut());
        // SAFETY: both returned references are opaque; all result slots are local.
        unsafe {
            assert_ne!(output_module(spec.handle(), &mut item, &mut module), 0);
            assert!(item.is_null() && module.is_null());
            let queue = |index| {
                Some(bae_aex_host::ipc::MovieQueue {
                    id: 123456,
                    index,
                    count: 2,
                    path: "original.b3o".into(),
                })
            };
            assert!(spec.confirm(queue(2)).is_err());
            spec.confirm(queue(1)).unwrap();
            let copy = spec.render_copy(null_mut());
            assert_eq!(output_module(spec.handle(), &mut item, &mut module), 0);
            assert!(!item.is_null() && !module.is_null());
            let first = (item, module);
            drop(spec);
            assert_eq!(output_module(copy.handle(), &mut item, &mut module), 0);
            assert_eq!(first, (item, module));
            let stale = copy.handle();
            drop(copy);
            assert!(queued(123456).is_none());
            assert_ne!(output_module(stale, &mut item, &mut module), 0);
            assert!(item.is_null() && module.is_null());
        }
    }

    #[test]
    fn each_profile_outlives_the_movie_and_unavailable_codes_have_no_claim() {
        let spec = Spec::new(
            "one",
            [1; 2],
            24 << 16,
            MovieTiming {
                first: 0,
                rate: FrameRate::FPS_24,
            },
            null_mut(),
        );
        let h = spec.handle();
        let (mut a, mut b) = (null_mut(), null_mut());
        let (mut p, mut t, mut m, mut r, mut valid) = (1, 2, 3, 4, 1);
        // SAFETY: local output slots and handles created by this suite.
        unsafe {
            assert_eq!(profile(1, h, &mut a), 0);
            assert!(a.is_null());
            assert_eq!(codes(h, &mut p, &mut t, &mut m, &mut r, &mut valid), 0);
            assert_eq!((p, t, m, r, valid), (0, 0, 0, 0, 0));
            let icc = bae_model::icc::rgb_profile("Panel", [[0.25; 3]; 3], &[]);
            spec.set_color(None, icc).unwrap();
            assert_eq!(profile(1, h, &mut a), 0);
            assert_eq!(profile(1, h, &mut b), 0);
            assert_ne!(a, b);
            drop(spec);
            assert_eq!(super::super::profiles::dispose(a), 0);
            assert_eq!(super::super::profiles::dispose(b), 0);
            assert_ne!(profile(1, h, &mut b), 0);
            assert!(b.is_null());
        }
    }

    #[test]
    fn movie_queries_keep_fractional_times_and_reject_invalid_outputs() {
        let timing = MovieTiming {
            first: -24,
            rate: FrameRate::FPS_23_976,
        };
        let open = |t| Spec::new("clock.b3o", [2, 2], 1_571_293, t, null_mut());
        let movie = open(timing);
        let id = movie.handle();
        // SAFETY: v9 callback slots, with locals, explicit nulls and an
        // expired opaque ID to exercise the error paths.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 9)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite6>();
            let first = io.AEGP_GetOutSpecStartFrame.unwrap();
            let start = io.AEGP_GetOutSpecStartTime.unwrap();
            let step = io.AEGP_GetOutSpecFrameTime.unwrap();
            let still = io.AEGP_GetOutSpecIsStill.unwrap();
            let mut value = ae::A_Time { value: 0, scale: 0 };
            let mut frame = 0;
            let mut flag = 1;
            assert_eq!(first(id, &mut frame), 0);
            assert_eq!(frame, -24);
            assert_eq!(start(id, &mut value), 0);
            assert_eq!((value.value, value.scale), (-24_024, 24_000));
            assert_eq!(step(id, &mut value), 0);
            assert_eq!((value.value, value.scale), (1001, 24_000));
            assert_eq!(still(id, &mut flag), 0);
            assert_eq!(flag, 0);
            movie
                .set_picture(bae_aex_host::ipc::MoviePicture {
                    aspect: Some([4, 3]),
                    poster: bae_model::Time(bae_model::Time::FLICKS_PER_SECOND * 15),
                    drop_frame: true,
                })
                .unwrap();
            let copy = movie.render_copy(null_mut());
            assert_eq!(
                io.AEGP_GetOutSpecPosterTime.unwrap()(copy.handle(), &mut value),
                0
            );
            assert_eq!((value.value, value.scale), (15, 1));
            assert_eq!(
                io.AEGP_GetOutSpecIsDropFrame.unwrap()(copy.handle(), &mut flag),
                0
            );
            assert_eq!(flag, 1);
            let mut ratio = ae::A_Ratio { num: 1, den: 0 };
            assert_ne!(io.AEGP_SetOutSpecHSF.unwrap()(id, &ratio), 0);
            assert_eq!(io.AEGP_GetOutSpecHSF.unwrap()(id, &mut ratio), 0);
            assert_eq!((ratio.num, ratio.den), (4, 3));
            assert_eq!(
                io.AEGP_GetOutSpecIsMissing.unwrap()(null_mut(), &mut flag),
                0
            );
            assert_eq!(flag, 1);
            assert_ne!(first(id, null_mut()), 0);
            let long = open(MovieTiming {
                first: 2_400_000,
                ..timing
            });
            assert_eq!(start(long.handle(), &mut value), 0);
            assert_eq!((value.value, value.scale), (100_100, 1));
            let huge = open(MovieTiming {
                first: i64::MAX,
                ..timing
            });
            assert_ne!(first(huge.handle(), &mut frame), 0);
            assert_eq!(frame, 0);
            assert_ne!(start(huge.handle(), &mut value), 0);
            assert_eq!((value.value, value.scale), (0, 0));
            drop(movie);
            assert_ne!(step(id, &mut value), 0);
            assert_ne!(still(id, &mut flag), 0);
        }
    }

    #[test]
    fn output_revisions_share_only_the_same_live_spec() {
        let open = || {
            Spec::new(
                "one.b3o",
                [64, 34],
                24 << 16,
                MovieTiming {
                    first: 37,
                    rate: FrameRate::FPS_24,
                },
                null_mut(),
            )
        };
        let one = open();
        let other = open();
        let h = one.handle();
        // SAFETY: use each table's exact named fields. A stale ID is opaque.
        unsafe {
            let v7 = &*crate::aegp::suite(NAME, 7)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite4>();
            let v8 = &*crate::aegp::suite(NAME, 8)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite5>();
            let v9 = &*crate::aegp::suite(NAME, 9)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite6>();
            let mut frame = 0;
            assert_eq!(v7.AEGP_GetOutSpecStartFrame.unwrap()(h, &mut frame), 0);
            assert_eq!(frame, 37);
            assert_eq!(v8.AEGP_SetOutSpecSoundRate.unwrap()(h, 44100.), 0);
            let mut hz = 0.;
            assert_eq!(v7.AEGP_GetOutSpecSoundRate.unwrap()(h, &mut hz), 0);
            assert_eq!(hz, 44100.);
            let mut duration = ae::A_Time {
                value: 3,
                scale: 24,
            };
            assert_eq!(v7.AEGP_SetOutSpecDuration.unwrap()(h, &duration), 0);
            assert_eq!(
                v9.AEGP_GetOutSpecDuration.unwrap()(other.handle(), &mut duration),
                0
            );
            assert_eq!((duration.value, duration.scale), (0, 0));
            assert_ne!(v8.AEGP_SetOutSpecDuration.unwrap()(h, std::ptr::null()), 0);
            assert_eq!(v8.AEGP_GetOutSpecDuration.unwrap()(h, &mut duration), 0);
            assert_eq!((duration.value, duration.scale), (3, 24));
            drop(one);
            assert_ne!(v7.AEGP_GetOutSpecStartFrame.unwrap()(h, &mut frame), 0);
            assert_eq!(frame, 0);
        }
    }

    // AE 26.2.1, B3ow OutputInfoChanged. The four getters returned
    // 48000, 2, 2, 2 before the change, then 44100, 1, 2, 2.
    #[test]
    fn movie_sound_layout_roundtrips_on_the_active_spec() {
        let timing = MovieTiming {
            first: 0,
            rate: FrameRate::FPS_24,
        };
        let spec = Spec::new("sound.b3o", [64, 34], 24 << 16, timing, null_mut());
        let h = spec.handle();
        spec.set_sound(bae_aex_host::ipc::MovieSound {
            rate: 48000,
            channels: 2,
            encoding: 2,
            bytes: 2,
        });
        // SAFETY: the live spec and all scalar slots match the v9 suite.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 9)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite6>();
            let read = || {
                let (mut hz, mut count, mut kind, mut bytes) = (0., 0, 0, 0);
                assert_eq!(io.AEGP_GetOutSpecSoundRate.unwrap()(h, &mut hz), 0);
                assert_eq!(io.AEGP_GetOutSpecSoundChannels.unwrap()(h, &mut count), 0);
                assert_eq!(io.AEGP_GetOutSpecSoundEncoding.unwrap()(h, &mut kind), 0);
                assert_eq!(io.AEGP_GetOutSpecSoundSampleSize.unwrap()(h, &mut bytes), 0);
                (hz, count, kind, bytes)
            };
            assert_eq!(read(), (48_000., 2, 2, 2));
            assert_eq!(io.AEGP_SetOutSpecSoundRate.unwrap()(h, 44_100.), 0);
            assert_eq!(io.AEGP_SetOutSpecSoundChannels.unwrap()(h, 1), 0);
            assert_eq!(read(), (44_100., 1, 2, 2));
        }
    }

    #[test]
    fn output_v9_keeps_options_and_filenames_with_their_own_spec() {
        let file = "镜头/cells.b3o";
        let saved = restore(vec![42]);
        let timing = MovieTiming {
            first: 0,
            rate: bae_model::FrameRate::FPS_24,
        };
        let spec = Spec::new(file, [64, 34], 24 << 16, timing, saved);
        let second = Spec::new(
            "other.b3o",
            [2, 3],
            12 << 16,
            MovieTiming {
                first: 0,
                rate: bae_model::FrameRate::new(12, 1),
            },
            restore(vec![]),
        );
        let h = spec.handle();
        // SAFETY: this is the v9 layout used by B3ow. The last call uses a
        // retired ID to check rejection without dereferencing any plug-in memory.
        unsafe {
            let io = &*crate::aegp::suite(NAME, 9)
                .unwrap()
                .cast::<ae::AEGP_IOOutSuite6>();
            let (mut width, mut height, mut rate, mut bits) = (0, 0, 0, 0);
            assert_eq!(io.AEGP_SetOutSpecSoundRate.unwrap()(h, 48000.0), 0);
            assert_eq!(io.AEGP_SetOutSpecSoundEncoding.unwrap()(h, 2), 0);
            assert_eq!(io.AEGP_SetOutSpecSoundSampleSize.unwrap()(h, 2), 0);
            assert_eq!(io.AEGP_SetOutSpecSoundChannels.unwrap()(h, 2), 0);
            assert_ne!(io.AEGP_SetOutSpecSoundRate.unwrap()(h, f64::NAN), 0);
            let sound = bae_aex_host::ipc::MovieSound {
                encoding: 2,
                rate: 48000,
                channels: 2,
                bytes: 2,
            };
            assert!(spec.accepts(sound));
            assert!(!second.accepts(sound));
            let mut time = ae::A_Time {
                value: 3,
                scale: 24,
            };
            let mut label: ae::AEIO_AlphaLabel = std::mem::zeroed();
            assert_eq!(
                io.AEGP_GetOutSpecDimensions.unwrap()(h, &mut width, &mut height),
                0
            );
            assert_eq!(io.AEGP_GetOutSpecFPS.unwrap()(h, &mut rate), 0);
            assert_eq!(io.AEGP_GetOutSpecDepth.unwrap()(h, &mut bits), 0);
            assert_eq!(io.AEGP_GetOutSpecDuration.unwrap()(h, &mut time), 0);
            assert_eq!(io.AEGP_GetOutSpecAlphaLabel.unwrap()(h, &mut label), 0);
            assert_eq!((width, height, rate, bits), (64, 34, 1572864, 24));
            assert_eq!(
                (time.value, time.scale, label.flags, label.alpha),
                (0, 0, 1, 1)
            );
            assert_eq!(io.AEGP_SetOutSpecDepth.unwrap()(h, 32), 0);
            assert_ne!(io.AEGP_SetOutSpecDepth.unwrap()(h, 48), 0);
            assert_ne!(
                io.AEGP_SetOutSpecAlphaLabel.unwrap()(h, std::ptr::null()),
                0
            );
            let straight = alpha_label(MovieAlpha::Straight);
            assert_eq!(io.AEGP_SetOutSpecAlphaLabel.unwrap()(h, &straight), 0);
            assert!(spec.matches_alpha(MovieAlpha::Straight));
            assert!(second.matches_alpha(MovieAlpha::Rgb));
            let mut out = std::ptr::null_mut();
            let mut reserved = 1;
            assert_eq!(
                io.AEGP_GetOutSpecFilePath.unwrap()(h, &mut out, &mut reserved),
                0
            );
            assert_eq!(reserved, 0);
            assert_eq!(
                script::taken_block(out),
                script::taken_block(script::utf16_handle(file))
            );
            let get = io.AEGP_GetOutSpecOptionsHandle.unwrap();
            let mut slot = std::ptr::null_mut();
            assert_eq!(get(h, &mut slot), 0);
            assert_eq!(slot, saved);
            assert_eq!(spec.live_options(), Some(saved));
            assert_eq!(
                io.AEGP_SetOutSpecOptionsHandle.unwrap()(h, second.options(), &mut slot),
                0
            );
            assert_eq!(script::taken_block(slot.cast()), [42]);
            assert!(spec.options().is_null());
            let stale = Spec::new(file, [1, 1], 1, timing, saved);
            assert_eq!(stale.live_options(), None);
            drop(spec);
            assert_ne!(get(h, &mut slot), 0);
            assert!(slot.is_null());
        }
    }
}
