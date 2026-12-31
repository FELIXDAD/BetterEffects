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

struct State {
    path: String,
    info: FileInfo,
    options: usize,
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
                info: FileInfo::default(),
                options: 0,
            },
        );
        Self(id)
    }

    pub(crate) fn handle(&self) -> Handle {
        self.0 as Handle
    }

    pub(crate) fn info(&self) -> FileInfo {
        live()[&self.0].info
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
    update(h, |s| s.info.size = [w, height])
}

unsafe extern "C" fn depth(h: Handle, bits: i16) -> Err {
    update(h, |s| s.info.depth = bits)
}

unsafe extern "C" fn fps(h: Handle, rate: i32) -> Err {
    update(h, |s| s.info.fps = rate)
}

unsafe extern "C" fn duration(h: Handle, time: *const ae::A_Time) -> Err {
    // SAFETY: the plug-in lends the time for this call.
    let Some(t) = (unsafe { time.as_ref() }) else {
        return bad();
    };
    update(h, |s| s.info.duration = (t.value, t.scale))
}

unsafe extern "C" fn alpha(h: Handle, label: *const ae::AEIO_AlphaLabel) -> Err {
    // SAFETY: copy the packed label before returning to the plug-in.
    let Some(a) = (unsafe { label.as_ref() }) else {
        return bad();
    };
    update(h, |s| {
        s.info.alpha = Some(FileAlpha {
            version: a.version,
            flags: a.flags,
            color: [a.red, a.green, a.blue],
            kind: a.alpha,
        })
    })
}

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
        f!("AEGP_SetInSpecNativeFPS", fps, i32),
        f!("AEGP_SetInSpecDepth", depth, i16),
        f!("AEGP_SetInSpecAlphaLabel", alpha, *const ae::AEIO_AlphaLabel),
        f!("AEGP_SetInSpecDuration", duration, *const ae::A_Time),
        f!("AEGP_SetInSpecDimensions", dimensions, i32, i32),
    ];
    by_name(NAME, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;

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
