//! Ordered queue events on the resident plug-in's main thread. All reads
//! are from the batch announced to it, never from a later project.
use after_effects_sys as ae;
use bae_aex_host::stay::{End, QueueEvent, QueueModule, QueueTask};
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
    static FRAME: RefCell<Option<Arc<QueueEvent>>> = const {RefCell::new(None)};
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
    match &*event {
        QueueEvent::Begin { .. } => BATCH.set(Some(event.clone())),
        QueueEvent::Warning { item, module, text } => {
            let inserted = BATCH.with_borrow_mut(|b| {
                let QueueEvent::Begin { items, .. } = Arc::make_mut(b.as_mut()?) else {
                    return None;
                };
                let target = items
                    .iter_mut()
                    .find(|t| t.id == *item)?
                    .outputs
                    .get_mut(*module)?;
                if target.warnings.contains(text) {
                    return None;
                }
                target.warnings.push(text.clone());
                Some(())
            });
            if inserted.is_none() {
                return;
            }
        }
        QueueEvent::Frame { .. } => FRAME.set(Some(event.clone())),
        _ => {}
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
                QueueEvent::Warning { item, text, .. } => {
                    h.AEGP_RQM_RenderJobItemReportLog.map(|f| {
                        let handle = utf16_handle(text);
                        let result = f(&mut data, session, *item, 0, handle);
                        super::script::free_mem(handle);
                        result
                    })
                }
                QueueEvent::Frame { item, done, .. } => h
                    .AEGP_RQM_RenderJobItemUpdated
                    .map(|f| f(&mut data, session, *item, *done as Id)),
                QueueEvent::Finished { item, status } => {
                    if let End::Failed(message) = status
                        && let Some(report) = h.AEGP_RQM_RenderJobItemReportLog
                    {
                        let handle = utf16_handle(message);
                        let code = report(&mut data, session, *item, 1, handle);
                        super::script::free_mem(handle);
                        if code != 0 {
                            eprintln!("bae-aex-runner: queue error listener failed ({code})");
                        }
                        if !ALL.with_borrow(|all| {
                            all.iter().any(|x| (x.plugin, x.data) == (l.plugin, l.data))
                        }) {
                            continue;
                        }
                    }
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
    FRAME.set(None);
    if matches!(*event, QueueEvent::End) {
        BATCH.set(None);
    }
}

fn batch<T>(read: impl FnOnce(Id, &str, &[QueueTask]) -> T) -> Option<T> {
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

fn get<T>(s: Id, out: *mut T, read: impl FnOnce(&str, &[QueueTask]) -> Option<T>) -> E {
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
    get(s, out, |_, items| items.get(index as usize).map(|t| t.id))
}

type N = ae::A_long;

fn task(items: &[QueueTask], id: Id) -> Option<&QueueTask> {
    items.iter().find(|t| t.id == id)
}

fn module(items: &[QueueTask], id: Id, m: N) -> Option<&QueueModule> {
    task(items, id)?.outputs.get(m as usize)
}

// Each output is independently optional. Clear both on failure.
fn pair(
    s: Id,
    key: *mut Mem,
    value: *mut Mem,
    read: impl FnOnce(&[QueueTask]) -> Option<(&str, &str)>,
) -> E {
    // SAFETY: the suite callers supply optional writable handles.
    unsafe {
        if !key.is_null() {
            key.write(std::ptr::null_mut());
        }
        if !value.is_null() {
            value.write(std::ptr::null_mut());
        }
    }
    if key == value {
        return bad();
    }
    batch(|session, _, items| {
        if session != s {
            return bad();
        }
        let Some((k, v)) = read(items) else {
            return bad();
        };
        // SAFETY: distinct outputs, one owned handle per requested string.
        unsafe {
            if !key.is_null() {
                key.write(utf16_handle(k));
            }
            if !value.is_null() {
                value.write(utf16_handle(v));
            }
        }
        ok()
    })
    .unwrap_or_else(bad)
}

fn entry(values: &[(String, String)], at: N) -> Option<(&str, &str)> {
    values
        .get(at as usize)
        .map(|(k, v)| (k.as_str(), v.as_str()))
}

unsafe extern "C" fn setting_count(s: Id, i: Id, out: *mut N) -> E {
    get(s, out, |_, all| {
        task(all, i)?.settings.len().try_into().ok()
    })
}
unsafe extern "C" fn setting(s: Id, i: Id, n: N, k: *mut Mem, v: *mut Mem) -> E {
    pair(s, k, v, |all| entry(&task(all, i)?.settings, n))
}
unsafe extern "C" fn modules(s: Id, i: Id, out: *mut N) -> E {
    get(s, out, |_, all| task(all, i)?.outputs.len().try_into().ok())
}
fn rows<const PROPERTIES: bool>(m: &QueueModule) -> &[(String, String)] {
    if PROPERTIES {
        &m.properties
    } else {
        &m.settings
    }
}
unsafe extern "C" fn module_count<const PROPS: bool>(s: Id, i: Id, m: N, out: *mut N) -> E {
    get(s, out, |_, all| {
        rows::<PROPS>(module(all, i, m)?).len().try_into().ok()
    })
}
unsafe extern "C" fn module_value<const PROPS: bool>(
    s: Id,
    i: Id,
    m: N,
    n: N,
    k: *mut Mem,
    v: *mut Mem,
) -> E {
    pair(s, k, v, |all| entry(rows::<PROPS>(module(all, i, m)?), n))
}
unsafe extern "C" fn warnings(s: Id, i: Id, m: N, out: *mut N) -> E {
    get(s, out, |_, all| {
        module(all, i, m)?.warnings.len().try_into().ok()
    })
}
unsafe extern "C" fn warning(s: Id, i: Id, m: N, n: N, out: *mut Mem) -> E {
    get(s, out, |_, all| {
        Some(utf16_handle(module(all, i, m)?.warnings.get(n as usize)?))
    })
}
struct Progress {
    total: usize,
    at: Option<(i64, bae_model::Time)>,
}

fn frame(i: Id, f: Id) -> Option<Progress> {
    FRAME.with_borrow(|slot| {
        let QueueEvent::Frame {
            item,
            done,
            total,
            at,
            ..
        } = slot.as_deref()?
        else {
            return None;
        };
        (*item == i && f == *done as Id).then_some(Progress {
            total: *total,
            at: *at,
        })
    })
}
unsafe extern "C" fn frame_count(s: Id, i: Id, f: Id, out: *mut N) -> E {
    get(s, out, |_, _| {
        frame(i, f).map(|frame| if frame.at.is_some() { 4 } else { 2 })
    })
}
unsafe extern "C" fn frame_value(s: Id, i: Id, f: Id, n: N, k: *mut Mem, v: *mut Mem) -> E {
    // SAFETY: the two optional outputs are the plug-in's.
    unsafe {
        if !k.is_null() {
            k.write(std::ptr::null_mut());
        }
        if !v.is_null() {
            v.write(std::ptr::null_mut());
        }
    }
    let Some(frame) = frame(i, f) else {
        return bad();
    };
    if k == v || batch(|id, _, _| id) != Some(s) {
        return bad();
    }
    let (name, value) = match (n, frame.at) {
        (0, _) => ("Frame", f.to_string()),
        (1, _) => ("Total Frames", frame.total.to_string()),
        (2, Some((number, _))) => ("Frame Number", number.to_string()),
        (3, Some((_, time))) => ("Time", time.as_seconds().to_string()),
        _ => return bad(),
    };
    // SAFETY: distinct outputs, checked above.
    unsafe {
        if !k.is_null() {
            k.write(utf16_handle(name));
        }
        if !v.is_null() {
            v.write(utf16_handle(&value));
        }
    }
    ok()
}

unsafe extern "C" fn thumbnail(
    s: Id,
    i: Id,
    f: Id,
    width: *mut N,
    height: *mut N,
    out: *mut Mem,
) -> E {
    // SAFETY: width and height are required. A caller may ask for the
    // dimensions alone, without taking ownership of a memory handle.
    unsafe {
        if !out.is_null() {
            out.write(std::ptr::null_mut());
        }
        if !width.is_null() {
            width.write(0);
        }
        if !height.is_null() {
            height.write(0);
        }
    }
    if width.is_null()
        || height.is_null()
        || width == height
        || batch(|id, _, _| id) != Some(s)
        || frame(i, f).is_none()
    {
        return bad();
    }
    FRAME.with_borrow(|slot| {
        let Some(QueueEvent::Frame {
            thumbnail: Some((w, h, pixels)),
            ..
        }) = slot.as_deref()
        else {
            return crate::gaps::refused_for(
                ae::PF_Err_INVALID_CALLBACK as _,
                "queue frame has no image",
            );
        };
        if !(1..=128).contains(w)
            || !(1..=128).contains(h)
            || pixels.len() != (*w * *h * 4) as usize
        {
            return bad();
        }
        // SAFETY: checked above. The plug-in owns a fresh block independent
        // of the listener and of any later callback for the same frame.
        unsafe {
            width.write(*w as N);
            height.write(*h as N);
            if !out.is_null() {
                out.write(super::script::new_block(pixels.clone()));
            }
        }
        ok()
    })
}

#[test]
fn thumbnails_are_scoped_to_the_current_frame_and_can_be_queried_without_copying() {
    BATCH.set(Some(Arc::new(QueueEvent::Begin {
        session: 7,
        project: String::new(),
        items: vec![],
    })));
    FRAME.set(Some(Arc::new(QueueEvent::Frame {
        item: 9,
        done: 2,
        total: 3,
        at: None,
        thumbnail: Some((2, 1, vec![4; 8])),
    })));
    let (mut w, mut h) = (0, 0);
    // SAFETY: valid dimensions, no pixel allocation requested.
    unsafe {
        assert_eq!(
            thumbnail(7, 9, 2, &mut w, &mut h, std::ptr::null_mut()),
            ok()
        );
        assert_eq!((w, h), (2, 1));
        for (s, i, f) in [(0, 9, 2), (7, 8, 2), (7, 9, 1)] {
            assert_ne!(
                thumbnail(s, i, f, &mut w, &mut h, std::ptr::null_mut()),
                ok()
            );
            assert_eq!((w, h), (0, 0));
        }
    }
    FRAME.set(None);
    BATCH.set(None);
}

pub(super) static SUITE: ae::AEGP_RenderQueueMonitorSuite1 = ae::AEGP_RenderQueueMonitorSuite1 {
    AEGP_RegisterListener: Some(register),
    AEGP_DeregisterListener: Some(remove),
    AEGP_GetProjectName: Some(project),
    AEGP_GetAppVersion: Some(version),
    AEGP_GetNumJobItems: Some(count),
    AEGP_GetJobItemID: Some(item),
    AEGP_GetNumJobItemRenderSettings: Some(setting_count),
    AEGP_GetJobItemRenderSetting: Some(setting),
    AEGP_GetNumJobItemOutputModules: Some(modules),
    AEGP_GetNumJobItemOutputModuleSettings: Some(module_count::<false>),
    AEGP_GetJobItemOutputModuleSetting: Some(module_value::<false>),
    AEGP_GetNumJobItemOutputModuleWarnings: Some(warnings),
    AEGP_GetJobItemOutputModuleWarning: Some(warning),
    AEGP_GetNumJobItemFrameProperties: Some(frame_count),
    AEGP_GetJobItemFrameProperty: Some(frame_value),
    AEGP_GetNumJobItemOutputModuleProperties: Some(module_count::<true>),
    AEGP_GetJobItemOutputModuleProperty: Some(module_value::<true>),
    AEGP_GetJobItemFrameThumbnail: Some(thumbnail),
};
