//! A point tracker for comparing the host's context, regions and pictures.
//! Moves enabled points by one pixel to the right, with known confidence.
#[allow(dead_code)]
#[path = "examiner/log.rs"]
mod log;

use after_effects_sys as ae;
use std::ptr;
use std::sync::atomic::{AtomicI32, AtomicPtr, Ordering};

type E = ae::A_Err;
type Global = ae::PT_TrackerPtr;
type Instance = ae::PT_TrackerInstancePtr;
type Ctx = ae::PT_TrackingContextPtr;
type Mem = ae::AEGP_MemHandle;
type Utility = ae::AEGP_TrackerUtilitySuite1;
static BASIC: AtomicPtr<ae::SPBasicSuite> = AtomicPtr::new(ptr::null_mut());
static ID: AtomicI32 = AtomicI32::new(0);

unsafe fn with<T>(name: &[u8], version: i32, f: impl FnOnce(&T) -> E) -> E {
    let n = name.as_ptr().cast();
    let mut slot = ptr::null();
    // SAFETY: name and version are paired with the table by the caller.
    unsafe {
        let b = &*BASIC.load(Ordering::Acquire);
        let err = b.AcquireSuite.unwrap()(n, version, &mut slot);
        if err != 0 || slot.is_null() {
            return 1;
        }
        let result = f(&*slot.cast());
        b.ReleaseSuite.unwrap()(n, version);
        result
    }
}

fn memory(name: &str, out: *mut Mem) -> E {
    // SAFETY: the tracker callbacks receive a writable output.
    unsafe {
        with(ae::kAEGPMemorySuite, 1, |m: &ae::AEGP_MemorySuite1| {
            let err = m.AEGP_NewMemHandle.unwrap()(
                ID.load(Ordering::Acquire),
                c"Test tracker".as_ptr(),
                1,
                0,
                out,
            );
            log::note(name, "allocate", "tracker", err, "");
            err
        })
    }
}

fn drop_memory(name: &str, read: impl FnOnce(&Utility, *mut Mem) -> E) -> E {
    // SAFETY: these callbacks receive only live tracker, instance or context handles.
    unsafe {
        with(ae::kAEGPTrackerUtilitySuite, 1, |u: &Utility| {
            let mut handle = ptr::null_mut();
            let e = read(u, &mut handle);
            log::note(name, "read", "tracker", e, &(!handle.is_null()).to_string());
            if e != 0 || handle.is_null() {
                return 1;
            }
            with(ae::kAEGPMemorySuite, 1, |m: &ae::AEGP_MemorySuite1| {
                m.AEGP_FreeMemHandle.unwrap()(handle)
            })
        })
    }
}
unsafe extern "C" fn setup(_: Global, out: *mut Mem) -> E {
    memory("setup", out)
}
fn byte(h: Mem, edit: impl FnOnce(&mut u8)) -> E {
    // SAFETY: the tracker owns a one-byte block or its flattened copy.
    unsafe {
        with(ae::kAEGPMemorySuite, 1, |m: &ae::AEGP_MemorySuite1| {
            let mut size = 0;
            let mut p = ptr::null_mut();
            if h.is_null()
                || m.AEGP_GetMemHandleSize.unwrap()(h, &mut size) != 0
                || size != 1
                || m.AEGP_LockMemHandle.unwrap()(h, &mut p) != 0
            {
                return 1;
            }
            if let Some(value) = p.cast::<u8>().as_mut() {
                edit(value);
            }
            m.AEGP_UnlockMemHandle.unwrap()(h)
        })
    }
}

unsafe extern "C" fn create(_: Instance, flat: Mem, out: *mut Mem) -> E {
    let mut value = 0;
    if !flat.is_null() && byte(flat, |v| value = *v) != 0 {
        return 1;
    }
    log::note("restore", "option", "tracker", 0, &value.to_string());
    if memory("create", out) != 0 {
        return 1;
    }
    // SAFETY: memory just allocated this handle.
    byte(unsafe { *out }, |v| *v = value)
}
unsafe extern "C" fn prepare(_: Ctx, out: *mut Mem) -> E {
    memory("prepare", out)
}
unsafe extern "C" fn finish(c: Ctx) -> E {
    // SAFETY: the last call for this context.
    drop_memory("AEGP_GetTrackData", |u, out| unsafe {
        u.AEGP_GetTrackData.unwrap()(c, out)
    })
}
unsafe extern "C" fn destroy(i: Instance) -> E {
    // SAFETY: the last call for this instance.
    drop_memory("AEGP_GetInstanceData", |u, out| unsafe {
        u.AEGP_GetInstanceData.unwrap()(i, out)
    })
}
unsafe extern "C" fn close(g: Global) -> E {
    // SAFETY: the last call for this tracker.
    drop_memory("AEGP_GetGlobalData", |u, out| unsafe {
        u.AEGP_GetGlobalData.unwrap()(g, out)
    })
}
unsafe extern "C" fn about(_: Global) -> E {
    0
}
fn instance(i: Instance, edit: impl FnOnce(&mut u8)) -> E {
    // SAFETY: called only while the host owns a live instance.
    unsafe {
        with(ae::kAEGPTrackerUtilitySuite, 1, |u: &Utility| {
            let mut handle = ptr::null_mut();
            let e = u.AEGP_GetInstanceData.unwrap()(i, &mut handle);
            if e != 0 {
                return e;
            }
            byte(handle, edit)
        })
    }
}

unsafe extern "C" fn options(i: Instance) -> E {
    instance(i, |v| *v = v.wrapping_add(1))
}
unsafe extern "C" fn flatten(i: Instance, out: *mut Mem) -> E {
    let mut value = 0;
    if instance(i, |v| value = *v) != 0 || memory("flatten", out) != 0 {
        return 1;
    }
    // SAFETY: the host receives a fresh copy.
    byte(unsafe { *out }, |v| *v = value)
}

unsafe fn image(name: &str, h: ae::AEGP_WorldH) -> E {
    if h.is_null() {
        return 1;
    }
    // SAFETY: a picture borrowed for this call from the tracker suite.
    unsafe {
        with(ae::kAEGPWorldSuite, 3, |w: &ae::AEGP_WorldSuite3| {
            let (mut width, mut height, mut p) = (0, 0, ptr::null_mut());
            let e = w.AEGP_GetSize.unwrap()(h, &mut width, &mut height);
            if e != 0 || width <= 0 || height <= 0 {
                return 1;
            }
            let e = w.AEGP_GetBaseAddr8.unwrap()(h, &mut p);
            let first = p.as_ref().map(|p| [p.alpha, p.red, p.green, p.blue]);
            log::note(
                name,
                "world",
                "track",
                e,
                &format!("{width} {height} {first:?}"),
            );
            e
        })
    }
}

unsafe extern "C" fn track(c: Ctx) -> E {
    // SAFETY: only handles returned during this track call are queried.
    unsafe {
        macro_rules! read {
            ($t:ident,$f:ident,$($a:expr),+) => {{
                log::at(stringify!($f));
                let code=$t.$f.unwrap()($($a),+);
                log::note(stringify!($f),"tracker","track",code,"");
                if code!=0{return code}
            }};
        }
        let code = with(ae::kAEGPTrackerUtilitySuite, 1, |u: &Utility| {
            let mut cancel = 0;
            read!(u, AEGP_HasUserCancelled, c, &mut cancel);
            let mut i = ptr::null_mut();
            let mut g = ptr::null_mut();
            read!(u, AEGP_GetTrackerInstanceFromTrackingContext, c, &mut i);
            read!(u, AEGP_GetTrackerFromTrackerInstance, i, &mut g);
            let mut h = ptr::null_mut();
            read!(u, AEGP_GetGlobalData, g, &mut h);
            if h.is_null() {
                return 1;
            }
            read!(u, AEGP_GetInstanceData, i, &mut h);
            if h.is_null() {
                return 1;
            }
            read!(u, AEGP_GetTrackData, c, &mut h);
            if h.is_null() {
                return 1;
            }
            log::note("cancelled", "value", "tracker", 0, &cancel.to_string());
            i32::from(cancel != 0)
        });
        if code != 0 {
            return code;
        }
        with(ae::kAEGPTrackerSuite, 1, |t: &ae::AEGP_TrackerSuite1| {
            let (mut n, mut w, mut h) = (0, 0, 0);
            read!(t, AEGP_GetNumFeatures, c, &mut n);
            read!(t, AEGP_GetTrackerSourceDimensions, c, &mut w, &mut h);
            log::note("source", "size", "track", 0, &format!("{n} {w} {h}"));
            let mut world = ptr::null_mut();
            read!(t, AEGP_GetFrameWorld, c, &mut world);
            if image("frame", world) != 0 {
                return 1;
            }
            for k in 0..n {
                let mut enabled = 0;
                read!(t, AEGP_ShouldTrackFeature, c, k, &mut enabled);
                log::note("enabled", &k.to_string(), "track", 0, &enabled.to_string());
                if enabled == 0 {
                    continue;
                }
                let mut rect = std::mem::zeroed();
                let mut search = std::mem::zeroed();
                read!(t, AEGP_GetFeatureRegionByIndex, c, k, &mut rect);
                read!(t, AEGP_GetSearchRegionByIndex, c, k, &mut search);
                log::note(
                    "regions",
                    &k.to_string(),
                    "track",
                    0,
                    &format!("{rect:?} {search:?}"),
                );
                read!(t, AEGP_GetFeatureWorldByIndex, c, k, &mut world);
                if image("feature", world) != 0 {
                    return 1;
                }
                rect.left += 1.0;
                rect.right += 1.0;
                read!(t, AEGP_SetFeatureRegionByIndex, c, k, &rect);
                read!(t, AEGP_SetAccuracyByIndex, c, k, 0.875);
            }
            0
        })
    }
}
static CALLBACKS: ae::PT_TrackerEntryPoints = ae::PT_TrackerEntryPoints {
    global_setup_func: Some(setup),
    global_setdown_func: Some(close),
    global_do_about_func: Some(about),
    instance_setup_func: Some(create),
    instance_setdown_func: Some(destroy),
    instance_flatten_func: Some(flatten),
    instance_do_options_func: Some(options),
    track_prepare_func: Some(prepare),
    track_func: Some(track),
    track_finish_func: Some(finish),
};

/// # Safety
/// Called at initialization with a valid basic suite and plug-in number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn GeneralMain(
    basic: *mut ae::SPBasicSuite,
    _: ae::A_long,
    _: ae::A_long,
    id: ae::AEGP_PluginID,
    _: *mut ae::AEGP_GlobalRefcon,
) -> E {
    BASIC.store(basic, Ordering::Release);
    ID.store(id, Ordering::Release);
    // SAFETY: the version is the one requested by the test and every callback is present.
    unsafe {
        with(ae::kAEGPRegisterSuite, 6, |r: &ae::AEGP_RegisterSuite5| {
            let v = ae::A_Version {
                majorS: 1,
                minorS: 0,
            };
            log::at("AEGP_RegisterTracker");
            let code = r.AEGP_RegisterTracker.unwrap()(
                v,
                v,
                id,
                ptr::null_mut(),
                c"BAE Test Tracker".as_ptr(),
                c"BAE Test Tracker".as_ptr(),
                &CALLBACKS,
            );
            log::note("AEGP_RegisterTracker", "v1", "start", code, "");
            code
        })
    }
}
