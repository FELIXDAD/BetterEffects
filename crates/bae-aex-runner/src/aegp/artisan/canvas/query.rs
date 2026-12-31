//! Coordinate queries borrow the scene for one callback, with their own
//! query token distinct from every render token.

use super::{ACTIVE, CURRENT, Canvas, Handle, Matrix, Scope, Time, ae, bad, fresh, ok};
use crate::aegp::artisan::{Query, Session};
use crate::aegp::{STUB_SLOTS, Stub, by_name};
use bae_aex_host::canvas::{Space, Transform};
use std::ffi::c_void;
use std::sync::Mutex;

impl Session {
    /// Let the selected renderer refine one coordinate conversion.
    pub fn transform(&mut self, mut request: Transform) -> Result<[[f64; 4]; 4], i32> {
        let _scope = Scope::install(std::mem::take(&mut request.scene), None);
        CURRENT.with_borrow_mut(|state| state.as_mut().unwrap().query = Some(Box::new(request)));
        let result = self.query(ae::PR_QueryType_TRANSFORM as _);
        if result != 0 {
            return Err(result);
        }
        CURRENT.with_borrow(|state| {
            state
                .as_ref()
                .and_then(|c| c.query.as_ref())
                .map(|x| x.matrix)
                .ok_or_else(bad)
        })
    }
}

unsafe fn get<T>(
    key: Query,
    out: *mut T,
    value: impl FnOnce(&Canvas, &Transform) -> Option<T>,
) -> i32 {
    // SAFETY: the suite caller supplies a single result of the declared type.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    if key.is_null() || ACTIVE.get().q != key {
        return bad();
    }
    CURRENT.with_borrow(|state| {
        let Some(c) = state else { return bad() };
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
    unsafe { get(q, out, |_, t| Some(Matrix { mat: t.matrix })) }
}

unsafe extern "C" fn set_matrix(q: Query, matrix: *mut Matrix) -> i32 {
    if q.is_null() || ACTIVE.get().q != q {
        return bad();
    }
    // SAFETY: copy the input while it is borrowed. Never store the pointer.
    let Some(matrix) = (unsafe { matrix.as_ref() }) else {
        return bad();
    };
    let values = matrix.mat;
    if !values.iter().flatten().all(|v| v.is_finite()) {
        return bad();
    }
    CURRENT.with_borrow_mut(|state| {
        let Some(t) = state.as_mut().and_then(|c| c.query.as_mut()) else {
            return bad();
        };
        t.matrix = values;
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
