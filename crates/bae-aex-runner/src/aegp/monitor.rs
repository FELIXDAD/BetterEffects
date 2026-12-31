//! Ordered queue events on the resident plug-in's main thread. All reads
//! are from the batch announced to it, never from a later project.
use after_effects_sys as ae;
use bae_aex_host::stay::{End, QueueEvent};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::{bad, fresh, ok, script::utf16_handle};

type E = ae::A_Err;
type Id = ae::AEGP_RQM_SessionId;
type Ref = ae::AEGP_RQM_Refcon;
type Mem = ae::AEGP_MemHandle;
type Callbacks = ae::AEGP_RQM_FunctionBlock1;

#[derive(Clone, Copy)]
struct Listener {
    plugin: ae::AEGP_PluginID,
    data: Ref,
    hooks: Callbacks,
}

thread_local! {
    static STARTING: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
    static ALL: RefCell<Rc<[Listener]>> = RefCell::default();
    static BATCH: RefCell<Option<Arc<QueueEvent>>> = const { RefCell::new(None) };
}

pub(crate) fn starting<T>(f: impl FnOnce() -> T) -> T {
    STARTING.set(true);
    let result = f();
    STARTING.set(false);
    result
}

pub(crate) fn listening() -> bool {
    ALL.with_borrow(|all| !all.is_empty())
}

unsafe extern "C" fn register(plugin: ae::AEGP_PluginID, data: Ref, hooks: *const Callbacks) -> E {
    // SAFETY: the plug-in supplies its table for this call. Copy it now.
    let Some(&hooks) = (unsafe { hooks.as_ref() }) else {
        return bad();
    };
    if !STARTING.get() || !crate::general::is_primary(plugin) {
        return crate::gaps::refused_for(
            ae::A_Err_PARAMETER as E,
            "AEGP_RegisterListener requires the starting general plug-in",
        );
    }
    ALL.with_borrow_mut(|all| {
        if all.iter().any(|l| (l.plugin, l.data) == (plugin, data)) {
            return bad();
        }
        // Change the snapshot only on registration or removal, never per frame.
        let listener = Listener {
            plugin,
            data,
            hooks,
        };
        *all = all.iter().copied().chain([listener]).collect();
        ok()
    })
}

unsafe extern "C" fn remove(plugin: ae::AEGP_PluginID, data: Ref) -> E {
    ALL.with_borrow_mut(|all| {
        let Some(i) = all
            .iter()
            .position(|l| (l.plugin, l.data) == (plugin, data))
        else {
            return bad();
        };
        *all = all[..i].iter().chain(&all[i + 1..]).copied().collect();
        ok()
    })
}

pub(crate) fn notify(event: Arc<QueueEvent>) {
    if matches!(*event, QueueEvent::Begin { .. }) {
        BATCH.set(Some(event.clone()));
    }
    let Some(session) = batch(|s, _, _| s) else {
        return;
    };
    let listeners = ALL.with_borrow(Rc::clone);
    for l in listeners.iter() {
        // A previous listener can remove this one.
        if !ALL.with_borrow(|all| {
            Rc::ptr_eq(all, &listeners)
                || all.iter().any(|x| (x.plugin, x.data) == (l.plugin, l.data))
        }) {
            continue;
        }
        let mut data = ae::AEGP_RQM_BasicData {
            pica_basicP: crate::host::suites(),
            aegp_plug_id: l.plugin,
            aegp_refconPV: l.data,
        };
        let h = &l.hooks;
        let _doing = crate::crash::doing("render queue listener");
        // SAFETY: hooks are owned by the resident library and called on
        // its thread. No mutable borrow is held across plug-in code.
        let result = unsafe {
            match &*event {
                QueueEvent::Begin { .. } => {
                    h.AEGP_RQM_RenderJobStarted.map(|f| f(&mut data, session))
                }
                QueueEvent::Started(i) => h
                    .AEGP_RQM_RenderJobItemStarted
                    .map(|f| f(&mut data, session, *i)),
                QueueEvent::Frame { item, done, .. } => h
                    .AEGP_RQM_RenderJobItemUpdated
                    .map(|f| f(&mut data, session, *item, *done as Id)),
                QueueEvent::Finished { item, status } => {
                    let end = match status {
                        End::Done => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_SUCCEEDED,
                        End::Stopped => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_ABORTED,
                        End::Failed(_) => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_ERRED,
                    };
                    h.AEGP_RQM_RenderJobItemEnded
                        .map(|f| f(&mut data, session, *item, end))
                }
                QueueEvent::End => h.AEGP_RQM_RenderJobEnded.map(|f| f(&mut data, session)),
            }
        };
        if let Some(e) = result
            && e != 0
        {
            eprintln!("bae-aex-runner: queue listener failed ({e})");
        }
    }
    if matches!(*event, QueueEvent::End) {
        BATCH.set(None);
    }
}

fn batch<T>(read: impl FnOnce(Id, &str, &[Id]) -> T) -> Option<T> {
    BATCH.with_borrow(|active| {
        let QueueEvent::Begin {
            session,
            project,
            items,
        } = active.as_deref()?
        else {
            return None;
        };
        Some(read(*session, project, items))
    })
}

fn get<T>(s: Id, out: *mut T, read: impl FnOnce(&str, &[Id]) -> Option<T>) -> E {
    // SAFETY: the suite callers provide their out parameters or null.
    let Some(out) = (unsafe { fresh(out) }) else {
        return bad();
    };
    match batch(|id, project, items| if id == s { read(project, items) } else { None }).flatten() {
        Some(value) => {
            *out = value;
            ok()
        }
        None => bad(),
    }
}

unsafe extern "C" fn project(s: Id, out: *mut Mem) -> E {
    get(s, out, |name, _| Some(utf16_handle(name)))
}
unsafe extern "C" fn version(s: Id, out: *mut Mem) -> E {
    get(s, out, |_, _| Some(utf16_handle(env!("CARGO_PKG_VERSION"))))
}
unsafe extern "C" fn count(s: Id, out: *mut ae::A_long) -> E {
    get(s, out, |_, items| items.len().try_into().ok())
}
unsafe extern "C" fn item(s: Id, index: ae::A_long, out: *mut Id) -> E {
    get(s, out, |_, items| items.get(index as usize).copied())
}

pub(super) static SUITE: ae::AEGP_RenderQueueMonitorSuite1 = ae::AEGP_RenderQueueMonitorSuite1 {
    AEGP_RegisterListener: Some(register),
    AEGP_DeregisterListener: Some(remove),
    AEGP_GetProjectName: Some(project),
    AEGP_GetAppVersion: Some(version),
    AEGP_GetNumJobItems: Some(count),
    AEGP_GetJobItemID: Some(item),
    AEGP_GetNumJobItemRenderSettings: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemRenderSettings
    ),
    AEGP_GetJobItemRenderSetting: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemRenderSetting
    ),
    AEGP_GetNumJobItemOutputModules: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemOutputModules
    ),
    AEGP_GetNumJobItemOutputModuleSettings: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemOutputModuleSettings
    ),
    AEGP_GetJobItemOutputModuleSetting: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemOutputModuleSetting
    ),
    AEGP_GetNumJobItemOutputModuleWarnings: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemOutputModuleWarnings
    ),
    AEGP_GetJobItemOutputModuleWarning: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemOutputModuleWarning
    ),
    AEGP_GetNumJobItemFrameProperties: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemFrameProperties
    ),
    AEGP_GetJobItemFrameProperty: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemFrameProperty
    ),
    AEGP_GetNumJobItemOutputModuleProperties: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetNumJobItemOutputModuleProperties
    ),
    AEGP_GetJobItemOutputModuleProperty: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemOutputModuleProperty
    ),
    AEGP_GetJobItemFrameThumbnail: missing!(
        AEGP_RenderQueueMonitorSuite1.AEGP_GetJobItemFrameThumbnail
    ),
};
