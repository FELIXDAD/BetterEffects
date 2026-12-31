//! Frame-local Canvas callbacks. Only the renderer's own active token
//! grants access. Group changes stay local to the current frame.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use after_effects_sys as ae;
use bae_aex_host::canvas::{Progress, Scene};

use super::super::{STUB_SLOTS, Stub, by_name};
use super::{ACTIVE, Render, bad, fresh, ok};

struct Canvas {
    scene: Scene,
    progress: Progress,
    sent: Option<Instant>,
    cancelled: bool,
}

thread_local! {
    static CURRENT: RefCell<Option<Canvas>> = const { RefCell::new(None) };
}

pub(super) struct Scope(Option<Canvas>);

impl Scope {
    pub(super) fn install(scene: Scene) -> Self {
        Self(CURRENT.replace(Some(Canvas {
            scene,
            progress: Progress::default(),
            sent: None,
            cancelled: false,
        })))
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.set(self.0.take());
    }
}

fn with(r: Render, visit: impl FnOnce(&mut Canvas) -> i32) -> i32 {
    if r.is_null() || ACTIVE.get().r != r {
        return bad();
    }
    CURRENT.with(|state| {
        let Ok(mut state) = state.try_borrow_mut() else {
            return bad();
        };
        state.as_mut().map_or_else(bad, visit)
    })
}

unsafe fn output<T>(r: Render, out: *mut T, get: impl FnOnce(&Canvas) -> Option<T>) -> i32 {
    // SAFETY: caller supplies a single writable C result or null.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with(r, |canvas| {
        let Some(value) = get(canvas) else {
            return bad();
        };
        *out = value;
        ok()
    })
}

unsafe extern "C" fn count(r: Render, out: *mut i32) -> i32 {
    // SAFETY: the suite's bin count output.
    unsafe { output(r, out, |c| c.scene.bins.len().try_into().ok()) }
}

unsafe extern "C" fn select(r: Render, index: i32) -> i32 {
    with(r, |c| {
        let index = index as usize;
        if index >= c.scene.bins.len() {
            return bad();
        }
        c.scene.current = index;
        ok()
    })
}

unsafe extern "C" fn kind(r: Render, out: *mut ae::AEGP_BinType) -> i32 {
    // SAFETY: the suite's bin type output.
    unsafe {
        output(r, out, |c| {
            let bin = c.scene.bins.get(c.scene.current)?;
            Some(if bin.three_d {
                ae::AEGP_BinType_3D as i32
            } else {
                ae::AEGP_BinType_2D as i32
            })
        })
    }
}

unsafe extern "C" fn progress<const LAYER: bool>(r: Render, done: i32, total: i32) -> i32 {
    with(r, |c| {
        let next = [done, total];
        let field = if LAYER {
            &mut c.progress.layer
        } else {
            &mut c.progress.work
        };
        let changed = *field != next;
        *field = next;
        // A tight per-pixel loop still polls the local atomic on every call.
        // Never flood the host with duplicates, even at 100%.
        if !c.cancelled && crate::interrupt::abort() != 0 {
            c.cancelled = true;
        }
        if !c.cancelled
            && (c
                .sent
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(100))
                || (changed && done == total && total > 0))
        {
            c.cancelled = crate::general::render_progress(c.progress);
            c.sent = Some(Instant::now());
        }
        if c.cancelled {
            ae::PF_Interrupt_CANCEL as i32
        } else {
            ok()
        }
    })
}

static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

macro_rules! callback {
    ($name:literal, $f:expr, $($arg:ty),*) => {
        ($name, slot!($f, unsafe extern "C" fn(Render, $($arg),*) -> i32))
    };
}

pub(crate) fn suite(version: i32) -> Option<*const c_void> {
    let functions = [
        callback!("AEGP_GetNumBinsToRender", count, *mut i32),
        callback!("AEGP_SetNthBin", select, i32),
        callback!("AEGP_GetBinType", kind, *mut i32),
        callback!("AEGP_ReportArtisanProgress", progress::<false>, i32, i32),
        callback!("AEGP_SetArtisanLayerProgress", progress::<true>, i32, i32),
    ];
    by_name(ae::kAEGPCanvasSuite, version, &functions, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::super::{Context, token};
    use super::*;
    use bae_aex_host::canvas::Bin;

    fn sample() -> Scene {
        Scene {
            bins: vec![
                Bin {
                    three_d: false,
                    layers: vec![1],
                },
                Bin {
                    three_d: true,
                    layers: vec![0],
                },
            ],
            current: 1,
        }
    }

    #[test]
    fn current_table_exposes_bin_callbacks_in_the_sdk_layout() {
        let _alone = crate::gaps::alone();
        let _scope = Scope::install(sample());
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        // SAFETY: this is the version represented by the typed bindings.
        let canvas = unsafe {
            &*suite(ae::kAEGPCanvasSuiteVersion8 as i32)
                .unwrap()
                .cast::<ae::AEGP_CanvasSuite8>()
        };
        active.enter(|| {
            let mut value = 0;
            // SAFETY: all result pointers refer to a live local.
            unsafe {
                assert_eq!(canvas.AEGP_GetNumBinsToRender.unwrap()(r, &mut value), 0);
                assert_eq!(value, 2);
                assert_eq!(canvas.AEGP_SetNthBin.unwrap()(r, 0), 0);
                assert_eq!(canvas.AEGP_GetBinType.unwrap()(r, &mut value), 0);
                assert_eq!(value, ae::AEGP_BinType_2D as i32);
            }
            ok()
        });
    }

    #[test]
    fn selection_is_scoped_and_invalid_indices_leave_it_unchanged() {
        let _alone = crate::gaps::alone();
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        let mut result = -1;
        // SAFETY: the fixture supplies writable outputs and opaque keys.
        unsafe {
            let _scope = Scope::install(sample());
            active.enter(|| {
                assert_eq!(count(r, &mut result), 0);
                assert_eq!(result, 2);
                for index in [-1, 2, i32::MAX] {
                    assert_ne!(select(r, index), 0);
                }
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_3D as i32);
                assert_eq!(select(r, 0), 0);
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_2D as i32);
                {
                    let _nested = Scope::install(sample());
                    assert_eq!(kind(r, &mut result), 0);
                    assert_eq!(result, ae::AEGP_BinType_3D as i32);
                }
                assert_eq!(kind(r, &mut result), 0);
                assert_eq!(result, ae::AEGP_BinType_2D as i32);
                assert_ne!(count(token(), &mut result), 0);
                assert_ne!(kind(r, std::ptr::null_mut()), 0);
                ok()
            });
            assert_ne!(count(r, &mut result), 0);
        }
    }

    #[test]
    fn both_counters_honour_cancellation_even_when_throttled() {
        let _alone = crate::gaps::alone();
        let _scope = Scope::install(sample());
        let r = token();
        let active = Context {
            r,
            ..Context::default()
        };
        // SAFETY: these callbacks take only a token and counters.
        active.enter(|| unsafe {
            assert_eq!(progress::<true>(r, 1, 3), 0);
            assert_eq!(progress::<false>(r, 4, 20), 0);
            with(r, |c| {
                assert_eq!(c.progress.layer, [1, 3]);
                assert_eq!(c.progress.work, [4, 20]);
                ok()
            });
            let cancel = ae::PF_Interrupt_CANCEL as i32;
            crate::interrupt::during(Some(&mut 1), || {
                assert_eq!(progress::<true>(r, 1, 3), cancel);
            });
            assert_eq!(progress::<false>(r, 4, 20), cancel);
            ok()
        });
    }
}
