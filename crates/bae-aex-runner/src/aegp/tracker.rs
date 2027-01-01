//! An analysis owns one tracker, instance and tracking context. Entry points
//! stay in their library's process. Only names are sent to the editor.
use after_effects_sys as ae;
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
    if key.is_empty() || name.is_empty() || track.is_none() {
        return bad();
    }
    ALL.with_borrow_mut(|all| {
        if all.iter().any(|(t, _)| t.match_name == key) {
            return bad();
        }
        all.push((
            Tracker {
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

pub fn open(plugin: &Path, key: &str) -> Result<(), String> {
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
                check(
                    "instance setup",
                    create(
                        session.instance,
                        ptr::null_mut(),
                        &mut session.instance_data,
                    ),
                )?;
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

fn write<T: Copy + Default>(out: *mut T, value: Option<T>) -> E {
    if out.is_null() {
        return bad();
    }
    // SAFETY: tracker callbacks accept a single C output, which may be
    // unaligned within the plug-in's packed structure.
    unsafe {
        out.write_unaligned(value.unwrap_or_default());
    }
    if value.is_some() { ok() } else { bad() }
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
