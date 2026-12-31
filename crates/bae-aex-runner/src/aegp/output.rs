//! IO Out v9. Specs are opaque, process-local IDs, never plug-in pointers.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::{STUB_SLOTS, Stub, bad, by_name, fresh, ok, script};
use after_effects_sys as ae;

type Handle = ae::AEIO_OutSpecH;
type Err = ae::A_Err;
type Options = *mut c_void;
const NAME: &[u8] = b"AEGP IO Out Suite\0";

struct State {
    path: String,
    size: [i32; 2],
    fps: i32,
    options: usize,
}

fn live() -> std::sync::MutexGuard<'static, BTreeMap<usize, State>> {
    static SPECS: Mutex<BTreeMap<usize, State>> = Mutex::new(BTreeMap::new());
    SPECS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Spec(usize);

impl Spec {
    pub(crate) fn new(path: &str, size: [i32; 2], fps: i32, options: Options) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        live().insert(
            id,
            State {
                path: path.into(),
                size,
                fps,
                options: options as usize,
            },
        );
        Self(id)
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
        unsafe extern "C" fn $name(h: Handle, out: *mut $ty) -> Err {
            // SAFETY: the caller supplies a writable slot of the exact suite type.
            let Some(out) = (unsafe { out.as_mut() }) else {
                return bad();
            };
            access(h, |$s| *out = $value)
        }
    };
}

getter!(fps, i32, |s| s.fps);
// OutputInfoChanged for an RGB movie in AE 26.2.1, before the first frame.
getter!(depth, i16, |_s| 24);
getter!(duration, ae::A_Time, |_s| ae::A_Time { value: 0, scale: 0 });
getter!(alpha, ae::AEIO_AlphaLabel, |_s| ae::AEIO_AlphaLabel {
    version: 0,
    flags: 1,
    red: 0,
    green: 0,
    blue: 0,
    alpha: 1,
});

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
        f!("AEGP_GetOutSpecDepth", depth, *mut i16),
        f!("AEGP_GetOutSpecAlphaLabel", alpha, *mut ae::AEIO_AlphaLabel),
        f!("AEGP_GetOutSpecDuration", duration, *mut ae::A_Time),
        f!("AEGP_GetOutSpecDimensions", dimensions, *mut i32, *mut i32),
    ];
    by_name(NAME, version, &given, &TABLES)
}

#[test]
fn output_v9_keeps_options_and_filenames_with_their_own_spec() {
    let file = "镜头/cells.b3o";
    let saved = restore(vec![42]);
    let spec = Spec::new(file, [64, 34], 24 << 16, saved);
    let second = Spec::new("other.b3o", [2, 3], 12 << 16, restore(vec![]));
    let h = spec.handle();
    // SAFETY: this is the v9 layout used by B3ow. The last call uses a
    // retired ID to check rejection without dereferencing any plug-in memory.
    unsafe {
        let io = &*crate::aegp::suite(NAME, 9)
            .unwrap()
            .cast::<ae::AEGP_IOOutSuite6>();
        let (mut width, mut height, mut rate, mut bits) = (0, 0, 0, 0);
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
        let stale = Spec::new(file, [1, 1], 1, saved);
        assert_eq!(stale.live_options(), None);
        drop(spec);
        assert_ne!(get(h, &mut slot), 0);
        assert!(slot.is_null());
    }
}
