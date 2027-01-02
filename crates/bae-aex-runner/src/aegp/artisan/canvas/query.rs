//! Coordinate queries borrow the scene for one callback, with their own
//! query token distinct from every render token.

use super::{ACTIVE, CURRENT, Canvas, Handle, Matrix, Scope, Time, ae, bad, fresh, ok};
use crate::aegp::artisan::{Query, Session};
use crate::aegp::{STUB_SLOTS, Stub, by_name};
use bae_aex_host::canvas::{Space, Transform};
use std::ffi::c_void;
use std::sync::Mutex;

mod lines;
use lines::{draw_procs, prepare_lines, unprepare_lines};

type Window = ae::AEGP_PlatformWindowRef;
type Bounds = ae::A_LegacyRect;
type Data = *mut c_void;
pub(in crate::aegp::artisan) type Private = std::rc::Rc<std::cell::RefCell<Vec<(i32, Data)>>>;

pub(in crate::aegp::artisan) fn lend(private: &Private) {
    CURRENT.with_borrow_mut(|state| {
        if let Some(c) = state {
            c.private = Some(private.clone());
        }
    });
}

pub(in crate::aegp::artisan) fn disposing(window: Window) -> Scope {
    let scope = Scope::install(Default::default(), None);
    CURRENT.with_borrow_mut(|state| state.as_mut().unwrap().window = window);
    scope
}

impl Session {
    fn optional(&self, kind: u32) -> i32 {
        match self.query(kind) {
            code if code == ae::PF_Err_INVALID_CALLBACK as i32 => ok(),
            other => other,
        }
    }

    pub(in crate::aegp::artisan) fn interactive(&self, render: impl FnOnce() -> i32) -> i32 {
        for kind in [
            ae::PR_QueryType_INTERACTIVE_WINDOW_CLEAR,
            ae::PR_QueryType_INTERACTIVE_WINDOW_FROZEN_PROXY,
        ] {
            let code = self.optional(kind as _);
            if code != 0 {
                return code;
            }
        }
        let code = render();
        if code != 0 {
            return code;
        }
        let code = self.lines();
        if code != 0 {
            return code;
        }
        self.optional(ae::PR_QueryType_INTERACTIVE_SWAP_BUFFER as _)
    }

    /// Let the selected renderer refine one coordinate conversion.
    pub fn transform(&mut self, mut request: Transform) -> Result<[[f64; 4]; 4], i32> {
        let _scope = Scope::install(std::mem::take(&mut request.scene), None);
        CURRENT.with_borrow_mut(|state| state.as_mut().unwrap().query = Some(Box::new(request)));
        let result = self.query(ae::PR_QueryType_TRANSFORM as _);
        if result != 0 {
            return Err(result);
        }
        result_matrix()
    }
}

pub(super) fn result_matrix() -> Result<[[f64; 4]; 4], i32> {
    CURRENT.with_borrow(|state| {
        let c = state.as_ref().ok_or_else(bad)?;
        let matrix = c.query.as_ref().ok_or_else(bad)?.matrix;
        // AE accepts an explicit zero matrix at SetXform, then fails
        // when using it. Never feed that result into projection.
        if c.query_written && matrix == [[0.; 4]; 4] {
            return Err(bad());
        }
        Ok(matrix)
    })
}

fn is_query(kind: ae::PR_QueryType) -> bool {
    ACTIVE.get().kind == kind
}

fn with_query(q: Query, mut visit: impl FnMut(&mut Canvas) -> i32) -> i32 {
    super::access(q.cast(), ACTIVE.get().q.cast(), &mut visit)
}

unsafe fn get<T>(key: Query, out: *mut T, value: impl Fn(&Canvas, &Transform) -> Option<T>) -> i32 {
    // SAFETY: the suite caller supplies a single result of the declared type.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with_query(key, |c| {
        let Some(found) = c.query.as_deref().and_then(|q| value(c, q)) else {
            return bad();
        };
        *out = found;
        ok()
    })
}

unsafe extern "C" fn space<const DST: bool>(q: Query, out: *mut u32) -> i32 {
    // SAFETY: the suite's coordinate system output.
    unsafe {
        get(q, out, |_, t| {
            Some(match t.spaces[usize::from(DST)] {
                Space::Layer => ae::AEGP_Query_Xform_LAYER as u32,
                Space::World => ae::AEGP_Query_Xform_WORLD as u32,
                Space::View => ae::AEGP_Query_Xform_VIEW as u32,
                Space::Screen => ae::AEGP_Query_Xform_SCREEN as u32,
            })
        })
    }
}

unsafe extern "C" fn query_comp(q: Query, out: *mut ae::AEGP_CompH) -> i32 {
    // SAFETY: the suite's writable composition handle.
    unsafe {
        get(q, out, |c, _| {
            Some(crate::aegp::script::item_handle(c.scene.comp.id).cast())
        })
    }
}

unsafe extern "C" fn subject<const CAMERA: bool>(q: Query, out: *mut Handle) -> i32 {
    // SAFETY: an absent camera is the default view.
    unsafe {
        get(q, out, |c, t| {
            if CAMERA {
                t.camera
                    .map_or(Some(std::ptr::null_mut()), |index| c.handle(index))
            } else {
                c.handle(t.layer)
            }
        })
    }
}

unsafe extern "C" fn query_time<const VIEW: bool>(q: Query, out: *mut Time) -> i32 {
    // SAFETY: the suite's time output.
    unsafe {
        get(q, out, |c, t| {
            let scale = c.scene.comp.frame_rate[0];
            let value = if VIEW { t.view_time } else { c.scene.time };
            (scale != 0).then_some(Time { value, scale })
        })
    }
}

unsafe extern "C" fn query_matrix(q: Query, out: *mut Matrix) -> i32 {
    // SAFETY: the suite's matrix output.
    // The host transform is a fallback. AE starts the plug-in's output at zero.
    unsafe {
        get(q, out, |c, t| {
            Some(Matrix {
                mat: if c.query_written {
                    t.matrix
                } else {
                    [[0.; 4]; 4]
                },
            })
        })
    }
}

unsafe extern "C" fn set_matrix(q: Query, matrix: *mut Matrix) -> i32 {
    with_query(q, |c| {
        let Some(t) = c.query.as_mut() else {
            return bad();
        };
        // SAFETY: copy the borrowed matrix. Never store its address.
        let Some(matrix) = (unsafe { matrix.as_ref() }) else {
            return bad();
        };
        let values = matrix.mat;
        if !values.iter().flatten().all(|v| v.is_finite()) {
            return bad();
        }
        t.matrix = values;
        c.query_written = true;
        ok()
    })
}

unsafe extern "C" fn window_ref(q: Query, out: *mut Window) -> i32 {
    // SAFETY: the suite's writable native reference.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with_query(q, |c| {
        if c.window.is_null() {
            return bad();
        }
        *out = c.window;
        ok()
    })
}

unsafe extern "C" fn clear(q: Query, window: *mut Window, area: *mut Bounds) -> i32 {
    if !is_query(ae::PR_QueryType_INTERACTIVE_WINDOW_CLEAR as _)
        || window.is_null()
        || area.is_null()
    {
        return bad();
    }
    with_query(q, |c| {
        let Some(rect) = c.scene.view.as_ref().and_then(super::view_bounds) else {
            return bad();
        };
        if c.window.is_null() {
            return bad();
        }
        // SAFETY: distinct typed outputs, valid for this query only.
        unsafe {
            window.write(c.window);
            area.write(rect);
        }
        ok()
    })
}

unsafe extern "C" fn frozen(q: Query, out: *mut u8) -> i32 {
    // SAFETY: the caller passes a writable Boolean.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with_query(q, |c| {
        let Some(v) = &c.scene.view else { return bad() };
        if !is_query(ae::PR_QueryType_INTERACTIVE_WINDOW_FROZEN_PROXY as _) {
            return bad();
        }
        *out = v.frozen.into();
        ok()
    })
}

unsafe extern "C" fn swap(q: Query, window: *mut Window, dst: *mut super::World) -> i32 {
    // SAFETY: the suite provides writable window and world handles.
    let (Some(window), Some(dst)) = (unsafe { (fresh(window), fresh(dst)) }) else {
        return bad();
    };
    with_query(q, |c| {
        if c.window.is_null() || !is_query(ae::PR_QueryType_INTERACTIVE_SWAP_BUFFER as _) {
            return bad();
        }
        let Some(p) = &mut c.pictures else {
            return bad();
        };
        *dst = p.buffer(false);
        *window = c.window;
        ok()
    })
}

// Private pointers stay in the same instance and on the renderer thread.
// No host mapping or other renderer can observe them.
unsafe extern "C" fn get_data(q: Query, index: i32, out: *mut Data) -> i32 {
    // SAFETY: an opaque pointer slot. The pointer itself is never followed.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    with_query(q, |c| {
        let Some(data) = &c.private else { return bad() };
        if index < 0 {
            return bad();
        }
        if let Some((_, value)) = data.borrow().iter().find(|(i, _)| *i == index) {
            *out = *value;
        }
        ok()
    })
}

unsafe extern "C" fn set_data(q: Query, index: i32, value: Data) -> i32 {
    with_query(q, |c| {
        let Some(data) = &c.private else { return bad() };
        if index < 0 {
            return bad();
        }
        let mut data = data.borrow_mut();
        data.retain(|(i, _)| *i != index);
        if !value.is_null() {
            data.push((index, value));
        }
        ok()
    })
}

static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

pub(in crate::aegp) fn suite(version: i32) -> Option<*const c_void> {
    macro_rules! callback {
        ($name:literal,$f:expr,$ty:ty) => {
            (
                $name,
                slot!($f, unsafe extern "C" fn(Query, *mut $ty) -> i32),
            )
        };
    }
    let functions = [
        callback!("AEGP_QueryWindowRef", window_ref, Window),
        callback!(
            "AEGP_QueryDrawProcs",
            draw_procs,
            ae::PR_InteractiveDrawProcs
        ),
        (
            "AEGP_QueryPrepareForLineDrawing",
            slot!(
                prepare_lines,
                unsafe extern "C" fn(
                    Query,
                    *mut Window,
                    *mut Bounds,
                    *mut ae::A_LPoint,
                    *mut ae::A_FloatPoint,
                ) -> i32
            ),
        ),
        callback!("AEGP_QueryUnprepareForLineDrawing", unprepare_lines, Window),
        (
            "AEGP_QueryWindowClear",
            slot!(
                clear,
                unsafe extern "C" fn(Query, *mut Window, *mut Bounds) -> i32
            ),
        ),
        callback!("AEGP_QueryFrozenProxy", frozen, u8),
        (
            "AEGP_QuerySwapBuffer",
            slot!(
                swap,
                unsafe extern "C" fn(Query, *mut Window, *mut super::World) -> i32
            ),
        ),
        (
            "AEGP_QueryGetData",
            slot!(get_data, unsafe extern "C" fn(Query, i32, *mut Data) -> i32),
        ),
        (
            "AEGP_QuerySetData",
            slot!(set_data, unsafe extern "C" fn(Query, i32, Data) -> i32),
        ),
        callback!("AEGP_QueryXformGetSrcType", space::<false>, u32),
        callback!("AEGP_QueryXformGetDstType", space::<true>, u32),
        callback!("AEGP_QueryXformGetComp", query_comp, ae::AEGP_CompH),
        callback!("AEGP_QueryXformGetLayer", subject::<false>, Handle),
        callback!("AEGP_QueryXformGetCamera", subject::<true>, Handle),
        callback!("AEGP_QueryXformGetTransformTime", query_time::<false>, Time),
        callback!("AEGP_QueryXformGetViewTime", query_time::<true>, Time),
        callback!("AEGP_QueryXformGetXform", query_matrix, Matrix),
        callback!("AEGP_QueryXformSetXform", set_matrix, Matrix),
    ];
    by_name(ae::kAEGPQueryXformSuite, version, &functions, &TABLES)
}

#[test]
fn window_query_data_stays_with_one_instance_and_context() {
    use crate::aegp::artisan::{Context, token};
    let private = Private::default();
    let window = token();
    let marker = token();
    let current = Context {
        q: token(),
        kind: ae::PR_QueryType_INTERACTIVE_WINDOW_CLEAR as _,
        ..Default::default()
    };
    let scene = bae_aex_host::canvas::Scene {
        view: Some(bae_aex_host::canvas::Viewport {
            size: [23, 37],
            frozen: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let _scope = Scope::install(scene, None);
    CURRENT.with_borrow_mut(|state| state.as_mut().unwrap().window = window);
    lend(&private);
    let mut slot = std::ptr::null_mut();
    let mut yes = 0;
    // SAFETY: initialized local slots for the lifetime of these calls.
    current.enter(|| unsafe {
        let mut bounds = std::mem::zeroed();
        assert_eq!(clear(current.q, &mut slot, &mut bounds), 0);
        assert_eq!([bounds.right, bounds.bottom], [23, 37]);
        assert_eq!(slot, window);
        assert_ne!(frozen(current.q, &mut yes), 0);
        assert_ne!(set_data(current.q, -1, marker), 0);
        assert_eq!(set_data(current.q, 2, marker), 0);
        0
    });
    let next = Context {
        q: token(),
        kind: ae::PR_QueryType_INTERACTIVE_WINDOW_FROZEN_PROXY as _,
        ..current
    };
    // SAFETY: stale tokens must be rejected before lookup.
    next.enter(|| unsafe {
        assert_ne!(get_data(current.q, 2, &mut slot), 0);
        assert!(slot.is_null());
        assert_eq!(frozen(next.q, &mut yes), 0);
        assert_eq!(yes, 1);
        assert_eq!(get_data(next.q, 2, &mut slot), 0);
        assert_eq!(slot, marker);
        lend(&Private::default());
        assert_eq!(get_data(next.q, 2, &mut slot), 0);
        assert!(slot.is_null());
        0
    });
}
