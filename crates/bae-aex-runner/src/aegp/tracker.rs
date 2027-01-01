//! An analysis owns one tracker, instance and tracking context. Entry points
//! stay in their library's process. Only names are sent to the editor.
use after_effects_sys as ae;
use bae_aex_host::ipc::{Depth, Reply, TrackFrame};
use bae_aex_host::stay::Tracker;
use std::cell::{Cell, RefCell};
use std::ffi::CStr;
use std::path::Path;
use std::ptr;

use super::{bad, ok};

type E = ae::A_Err;
type Global = ae::PT_TrackerPtr;
type Instance = ae::PT_TrackerInstancePtr;
type Context = ae::PT_TrackingContextPtr;
type Memory = ae::AEGP_MemHandle;
type Callbacks = ae::PT_TrackerEntryPoints;

thread_local! {
    static ALL: RefCell<Vec<(Tracker,Callbacks)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<usize> = const { Cell::new(1) };
    static ACTIVE: Cell<Option<Session>> = const { Cell::new(None) };
}

pub(super) fn register(key: &CStr, name: &CStr, hooks: Callbacks) -> E {
    let Ok(key) = key.to_str() else { return bad() };
    let track = hooks.track_func;
    let edit = hooks.instance_do_options_func;
    let flatten = hooks.instance_flatten_func;
    if key.is_empty() || name.is_empty() || track.is_none() {
        return bad();
    }
    ALL.with_borrow_mut(|all| {
        if all.iter().any(|(t, _)| t.match_name == key) {
            return bad();
        }
        all.push((
            Tracker {
                options: edit.is_some() && flatten.is_some(),
                match_name: key.into(),
                name: name.to_string_lossy().into_owned(),
            },
            hooks,
        ));
        ok()
    })
}

pub(crate) fn registered() -> Vec<Tracker> {
    ALL.with_borrow(|all| all.iter().map(|(t, _)| t.clone()).collect())
}

#[derive(Clone, Copy)]
struct Session {
    global: Global,
    instance: Instance,
    context: Context,
    global_data: Memory,
    instance_data: Memory,
    track_data: Memory,
    hooks: Callbacks,
    stage: u8,
}

fn check(name: &str, code: E) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(format!("tracker {name} failed ({code})"))
    }
}

pub fn open(plugin: &Path, key: &str, options: Option<bae_model::Bytes>) -> Result<(), String> {
    if ACTIVE.get().is_some() {
        return Err("a tracker is already open".into());
    }
    crate::general::stay(plugin)?;
    let hooks = ALL
        .with_borrow(|all| all.iter().find(|(t, _)| t.match_name == key).map(|p| p.1))
        .ok_or("tracker not registered by the plug-in")?;
    // Tokens are opaque. Never read a plug-in-supplied pointer as a session.
    let id = NEXT.replace(NEXT.get() + 3);
    let mut session = Session {
        global: ptr::without_provenance_mut(id),
        instance: ptr::without_provenance_mut(id + 1),
        context: ptr::without_provenance_mut(id + 2),
        global_data: ptr::null_mut(),
        instance_data: ptr::null_mut(),
        track_data: ptr::null_mut(),
        hooks,
        stage: 0,
    };
    let _doing = crate::crash::doing("tracker setup");
    ACTIVE.set(Some(session));
    // SAFETY: the library remains loaded in this runner. Each output is
    // valid for one callback, with no borrow of the registry held.
    let result = unsafe {
        (|| {
            if let Some(setup) = hooks.global_setup_func {
                check("setup", setup(session.global, &mut session.global_data))?;
            }
            session.stage = 1;
            ACTIVE.set(Some(session));
            if let Some(create) = hooks.instance_setup_func {
                let flat = options
                    .filter(|data| !data.is_empty())
                    .map_or(ptr::null_mut(), |data| {
                        super::script::new_block(data.into_vec())
                    });
                let code = create(session.instance, flat, &mut session.instance_data);
                if !flat.is_null() && session.instance_data != flat {
                    drop(super::script::take_flat(flat));
                }
                check("instance setup", code)?;
            }
            session.stage = 2;
            ACTIVE.set(Some(session));
            Ok(())
        })()
    };
    if result.is_err() {
        let _ = close();
    }
    result
}

/// Run only on a fresh instance in a dedicated, visible runner. A failing
/// callback must not replace the last known good settings in the document.
pub fn options() -> Result<bae_model::Bytes, String> {
    let s = ACTIVE
        .get()
        .filter(|s| s.stage == 2)
        .ok_or("no editable tracker")?;
    let edit = s
        .hooks
        .instance_do_options_func
        .ok_or("no tracker options")?;
    let flatten = s
        .hooks
        .instance_flatten_func
        .ok_or("no tracker flatten callback")?;
    let _doing = crate::crash::doing("tracker options");
    let mut flat = ptr::null_mut();
    // SAFETY: the session and library remain live. A returned block is
    // owned by us unless the plug-in reused its instance or global handle.
    unsafe {
        check("options", edit(s.instance))?;
        let result = check("flatten", flatten(s.instance, &mut flat));
        if flat.is_null() {
            return result.map(|()| Vec::new().into());
        }
        let bytes = if flat == s.instance_data || flat == s.global_data {
            result?;
            super::script::bytes_of(flat)
        } else {
            // Release a distinct allocation even if the callback failed.
            let owned = super::script::take_flat(flat);
            result?;
            owned
        };
        bytes
            .map(Into::into)
            .ok_or_else(|| "invalid tracker options handle".to_owned())
    }
}

/// Release only successfully established levels, even after an error.
pub fn close() -> Result<(), String> {
    let Some(mut s) = ACTIVE.get() else {
        return Ok(());
    };
    let _doing = crate::crash::doing("tracker setdown");
    let mut result = Ok(());
    // SAFETY: tear down in reverse order. Each data handle is still
    // accessible to its owner for the duration of its last callback.
    unsafe {
        if s.stage >= 3
            && let Some(f) = s.hooks.track_finish_func
        {
            result = check("finish", f(s.context));
        }
        s.context = ptr::null_mut();
        ACTIVE.set(Some(s));
        if s.stage >= 2
            && let Some(f) = s.hooks.instance_setdown_func
        {
            result = result.and(check("instance setdown", f(s.instance)));
        }
        s.instance = ptr::null_mut();
        ACTIVE.set(Some(s));
        if s.stage >= 1
            && let Some(f) = s.hooks.global_setdown_func
        {
            result = result.and(check("setdown", f(s.global)));
        }
    }
    ACTIVE.set(None);
    result
}

fn write<T: Copy>(out: *mut T, value: Option<T>) -> E {
    if out.is_null() {
        return bad();
    }
    // SAFETY: tracker callbacks accept a single C output, which may be
    // unaligned within the plug-in's packed structure.
    unsafe {
        if let Some(value) = value {
            out.write_unaligned(value);
            ok()
        } else {
            out.write_bytes(0, 1);
            bad()
        }
    }
}

macro_rules! query {
    ($fn:ident,$arg:ty,$handle:ident,$ty:ty,$field:ident) => {
        unsafe extern "C" fn $fn(id: $arg, out: *mut $ty) -> E {
            write(
                out,
                ACTIVE
                    .get()
                    .filter(|s| !id.is_null() && s.$handle == id)
                    .map(|s| s.$field),
            )
        }
    };
}
query!(global, Instance, instance, Global, global);
query!(instance, Context, context, Instance, instance);
query!(global_data, Global, global, Memory, global_data);
query!(instance_data, Instance, instance, Memory, instance_data);
query!(track_data, Context, context, Memory, track_data);

unsafe extern "C" fn cancelled(id: Context, out: *mut ae::A_Boolean) -> E {
    write(
        out,
        ACTIVE
            .get()
            .filter(|s| !id.is_null() && s.context == id)
            .map(|_| u8::from(crate::interrupt::abort() != 0)),
    )
}

pub(super) static UTILITY: ae::AEGP_TrackerUtilitySuite1 = ae::AEGP_TrackerUtilitySuite1 {
    AEGP_HasUserCancelled: Some(cancelled),
    AEGP_GetTrackerFromTrackerInstance: Some(global),
    AEGP_GetTrackerInstanceFromTrackingContext: Some(instance),
    AEGP_GetGlobalData: Some(global_data),
    AEGP_GetInstanceData: Some(instance_data),
    AEGP_GetTrackData: Some(track_data),
};

struct Frame {
    context: Context,
    frame: TrackFrame,
    pictures: Vec<ae::PF_LayerDef>,
    confidence: Vec<f32>,
    features: Vec<Feature>,
}

// AE numbers only enabled features. Keep the original point for the reply
// so a disabled point stays untouched even when it precedes the active one.
struct Feature {
    point: usize,
    patch: Option<(ae::PF_LayerDef, Vec<u8>)>,
}

type Rect = ae::A_FloatRect;
type World = ae::AEGP_WorldH;
fn during<T>(c: Context, f: impl FnOnce(&mut Frame) -> Option<T>) -> Option<T> {
    FRAME.with_borrow_mut(|state| f(state.as_mut().filter(|s| s.context == c)?))
}

unsafe extern "C" fn count(c: Context, out: *mut i32) -> E {
    write(out, during(c, |s| Some(s.features.len() as i32)))
}
unsafe extern "C" fn dimensions(c: Context, w: *mut i32, h: *mut i32) -> E {
    let size = during(c, |s| Some(s.frame.pictures[s.frame.current]));
    let x = write(w, size.map(|[x, _]| x as i32));
    let y = write(h, size.map(|[_, y]| y as i32));
    if x != 0 { x } else { y }
}
unsafe extern "C" fn enabled(c: Context, i: i32, out: *mut ae::A_Boolean) -> E {
    write(out, during(c, |s| s.features.get(i as usize).map(|_| 1)))
}
unsafe extern "C" fn region<const SEARCH: bool>(c: Context, i: i32, out: *mut Rect) -> E {
    write(
        out,
        during(c, |s| {
            let p = &s.frame.points[s.features.get(i as usize)?.point];
            let [left, top, right, bottom] = if SEARCH { p.search } else { p.feature };
            Some(Rect {
                left,
                top,
                right,
                bottom,
            })
        }),
    )
}
unsafe extern "C" fn picture(c: Context, out: *mut World) -> E {
    write(
        out,
        during(c, |s| {
            Some(ptr::from_mut(&mut s.pictures[s.frame.current]).cast())
        }),
    )
}
unsafe extern "C" fn reference(c: Context, i: i32, out: *mut World) -> E {
    write(
        out,
        during(c, |s| {
            let (layer, _) = s.features.get_mut(i as usize)?.patch.as_mut()?;
            Some(ptr::from_mut(layer).cast())
        }),
    )
}
unsafe extern "C" fn located(c: Context, i: i32, r: *const Rect) -> E {
    if r.is_null() {
        return bad();
    }
    // SAFETY: the plug-in supplies one rectangle for this call.
    let r = unsafe { r.read_unaligned() };
    let rect = [r.left, r.top, r.right, r.bottom];
    if !rect.iter().all(|v| (*v as f32).is_finite()) || r.left >= r.right || r.top >= r.bottom {
        return bad();
    }
    during(c, |s| {
        s.frame.points[s.features.get(i as usize)?.point].feature = rect;
        Some(ok())
    })
    .unwrap_or_else(bad)
}
unsafe extern "C" fn accuracy(c: Context, i: i32, score: f64) -> E {
    if !(0.0..=1.0).contains(&score) {
        return bad();
    }
    during(c, |s| {
        s.confidence[s.features.get(i as usize)?.point] = score as f32;
        Some(ok())
    })
    .unwrap_or_else(bad)
}

pub(super) static SUITE: ae::AEGP_TrackerSuite1 = ae::AEGP_TrackerSuite1 {
    AEGP_GetNumFeatures: Some(count),
    AEGP_GetFeatureRegionByIndex: Some(region::<false>),
    AEGP_GetSearchRegionByIndex: Some(region::<true>),
    AEGP_GetFeatureWorldByIndex: Some(reference),
    AEGP_GetFrameWorld: Some(picture),
    AEGP_GetTrackerSourceDimensions: Some(dimensions),
    AEGP_SetFeatureRegionByIndex: Some(located),
    AEGP_SetAccuracyByIndex: Some(accuracy),
    AEGP_ShouldTrackFeature: Some(enabled),
};

thread_local! {
    static FRAME:RefCell<Option<Frame>>=const { RefCell::new(None) };
}

/// Pictures and all world handles are borrowed only during this callback.
pub fn track(frame: TrackFrame, memory: &mut [u8]) -> Reply {
    let Some(mut s) = ACTIVE.get() else {
        return Reply::Failed("no active tracker".into());
    };
    let Some(ranges) = frame
        .layout()
        .filter(|r| r.last().is_some_and(|p| p.end <= memory.len()))
    else {
        return Reply::Failed("invalid tracker pictures".into());
    };
    // AE lends the reference patch, not the entire reference picture.
    // Own each patch for this call so edge pixels have a complete last row
    // and changing the feature rectangle does not invalidate a borrowed world.
    let mut features = Vec::with_capacity(frame.points.len());
    for (index, point) in frame.points.iter().enumerate() {
        if !point.enabled {
            continue;
        }
        let [w, h] = frame.pictures[point.reference];
        let [l, t, r, b] = point.feature;
        let x = l.floor().clamp(0., w as f64) as usize;
        let y = t.floor().clamp(0., h as f64) as usize;
        let right = r.ceil().clamp(0., w as f64) as usize;
        let bottom = b.ceil().clamp(0., h as f64) as usize;
        if right <= x || bottom <= y {
            features.push(Feature {
                point: index,
                patch: None,
            });
            continue;
        }
        let source = &memory[ranges[point.reference].clone()];
        let width = right - x;
        let height = bottom - y;
        let mut pixels = Vec::new();
        if pixels.try_reserve_exact(width * height * 4).is_err() {
            return Reply::Failed("cannot allocate the feature patch".into());
        }
        for row in y..bottom {
            let at = (row * w as usize + x) * 4;
            pixels.extend_from_slice(&source[at..at + width * 4]);
        }
        let layer = crate::host::World {
            width: width as u32,
            height: height as u32,
            depth: Depth::Eight,
            origin: [0; 2],
            pixels: &mut pixels,
        }
        .layer();
        features.push(Feature {
            point: index,
            patch: Some((layer, pixels)),
        });
    }
    let mut pictures = Vec::with_capacity(ranges.len());
    let mut rest = memory;
    let mut at = 0;
    for (range, &[width, height]) in ranges.into_iter().zip(&frame.pictures) {
        let (pixels, tail) = rest[range.start - at..].split_at_mut(range.len());
        pictures.push(
            crate::host::World {
                width,
                height,
                depth: Depth::Eight,
                origin: [0, 0],
                pixels,
            }
            .layer(),
        );
        rest = tail;
        at = range.end;
    }
    let confidence = vec![0.; frame.points.len()];
    FRAME.set(Some(Frame {
        context: s.context,
        frame,
        pictures,
        confidence,
        features,
    }));
    let _doing = crate::crash::doing("tracker analysis");
    // SAFETY: all pictures stay mapped until FRAME is taken back below.
    // Prepare may already query the first picture and its regions.
    let result = unsafe {
        (|| {
            if s.stage == 2 {
                if let Some(prepare) = s.hooks.track_prepare_func {
                    check("prepare", prepare(s.context, &mut s.track_data))?;
                }
                s.stage = 3;
                ACTIVE.set(Some(s));
            }
            check("analysis", s.hooks.track_func.unwrap()(s.context))
        })()
    };
    let state = FRAME.take().unwrap();
    if crate::interrupt::abort() != 0 {
        return Reply::Cancelled;
    }
    if let Err(e) = result {
        return Reply::Failed(e);
    }
    Reply::Tracked(
        state
            .frame
            .points
            .iter()
            .zip(state.confidence)
            .map(|(p, score)| {
                let [l, t, r, b] = p.feature;
                [((l + r) * 0.5) as f32, ((t + b) * 0.5) as f32, score]
            })
            .collect(),
    )
}
