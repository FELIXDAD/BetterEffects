//! Render Queue Monitor. The worker publishes queue events, not SDK IDs.
//! Session state and all calls into a listener live on its own main thread.

use super::*;
use crate::aegp::script::{new_block, take_flat};
use crate::general::service;
use bae_aex_host::service::Op;
use serde_json::Value;
use std::cell::{Cell, RefCell};

type Id = ae::AEGP_RQM_SessionId;
type Long = ae::A_long;
type Mem = ae::AEGP_MemHandle;

const PATH: &str = "io/queue";
type Fields = Vec<(String, String)>;

struct Source {
    key: u64,
    settings: Fields,
    outputs: Vec<(Fields, Fields)>,
}

enum Update {
    Begin(String, Vec<Source>),
    Item(u64),
    Frame(usize, Option<i64>, u32, u32),
    Warning(usize, String),
    Done,
    Stopped,
    Failed(String),
    Finish,
}

// Keep the queue's numeric settings on the wire. Labels, formatting and
// the distinction between properties and settings belong to the listener.
fn fields(raw: &Value) -> Option<Fields> {
    let mut result = Vec::new();
    for (name, value) in raw.as_object()? {
        let label = match (name.as_str(), value.as_i64()) {
            ("Quality", Some(n)) => match n {
                -1 => "Current Settings",
                0 => "Wireframe",
                1 => "Draft",
                2 => "Best",
                _ => return None,
            }
            .to_owned(),
            ("Channels", Some(n)) => match n {
                0 => "RGB",
                1 => "RGB + Alpha",
                2 => "Alpha",
                _ => return None,
            }
            .to_owned(),
            ("Resolution" | "Resize to", _) => {
                let x = value["x"].as_u64()?;
                let y = value["y"].as_u64()?;
                if name == "Resize to" && !raw["Resize"].as_bool().unwrap_or(false) {
                    continue;
                }
                format!("{x} x {y}")
            }
            ("Audio Sample Rate", Some(n)) => format!("{} kHz", n as f64 / 1000.),
            ("Format" | "Output File Info", _) => continue,
            _ if value.is_boolean() || value.is_number() => value.to_string(),
            _ => continue,
        };
        result.push((name.clone(), label));
    }
    Some(result)
}

fn source(row: &Value) -> Option<Source> {
    let mut settings = fields(&row[4])?;
    settings.extend([
        ("Comp Name".into(), row[1].as_str()?.into()),
        ("Start Frame".into(), row[2].as_i64()?.to_string()),
        ("End Frame".into(), row[3].as_i64()?.to_string()),
    ]);
    let mut outputs = Vec::new();
    for module in row[5].as_array()? {
        let mut options = fields(&module[3])?;
        options.push(("Format".into(), module[2].as_str()?.into()));
        let props = vec![
            ("File Name".into(), module[0].as_str()?.into()),
            ("Sequence".into(), module[1].as_bool()?.to_string()),
        ];
        outputs.push((options, props));
    }
    Some(Source {
        key: row[0].as_u64()?,
        settings,
        outputs,
    })
}

fn update_from(raw: &Value) -> Option<Update> {
    Some(match raw[0].as_str()? {
        "begin" => Update::Begin(
            raw[1].as_str()?.into(),
            raw[2]
                .as_array()?
                .iter()
                .map(source)
                .collect::<Option<_>>()?,
        ),
        "item" => Update::Item(raw[1].as_u64()?),
        "frame" => Update::Frame(
            raw[1].as_u64()?.try_into().ok()?,
            if raw[2].is_null() {
                None
            } else {
                Some(raw[2].as_i64()?)
            },
            raw[3].as_u64()?.try_into().ok()?,
            raw[4].as_u64()?.try_into().ok()?,
        ),
        "warning" => Update::Warning(raw[1].as_u64()?.try_into().ok()?, raw[2].as_str()?.into()),
        "failed" => Update::Failed(raw[1].as_str()?.into()),
        "stopped" => Update::Stopped,
        "done" => Update::Done,
        "finish" => Update::Finish,
        _ => return None,
    })
}

// Registrations belong to the plug-in's main thread. The block is caller-owned
// only for the duration of RegisterListener. Keep a copy with the opaque refcon.
type Listener = (
    ae::AEGP_PluginID,
    ae::AEGP_RQM_Refcon,
    ae::AEGP_RQM_FunctionBlock1,
);

thread_local! {
    static LISTENERS: std::cell::RefCell<Vec<Listener>> = const { std::cell::RefCell::new(Vec::new()) };
}

unsafe extern "C" fn register_listener(
    plugin: ae::AEGP_PluginID,
    data: ae::AEGP_RQM_Refcon,
    callbacks: *const ae::AEGP_RQM_FunctionBlock1,
) -> E {
    // SAFETY: the plug-in supplies its callback table for this call.
    let Some(&callbacks) = (unsafe { callbacks.as_ref() }) else {
        return bad();
    };
    if !crate::general::is_primary(plugin) {
        return bad();
    }
    let result = LISTENERS.with_borrow_mut(|entries| {
        if entries.iter().any(|e| (e.0, e.1) == (plugin, data)) {
            return bad();
        }
        entries.push((plugin, data, callbacks));
        ok()
    });
    if result == ok()
        && LISTENERS.with_borrow(Vec::len) == 1
        && let Err(code) = subscribe(true)
    {
        LISTENERS.with_borrow_mut(Vec::clear);
        return code;
    }
    result
}

unsafe extern "C" fn remove_listener(plugin: ae::AEGP_PluginID, data: ae::AEGP_RQM_Refcon) -> E {
    let result = LISTENERS.with_borrow_mut(|entries| {
        let Some(i) = entries.iter().position(|e| (e.0, e.1) == (plugin, data)) else {
            return bad();
        };
        entries.remove(i);
        ok()
    });
    if result == ok() && !listening() {
        SESSION.set(None);
        if let Err(code) = subscribe(false) {
            return code;
        }
    }
    result
}

pub(crate) fn listening() -> bool {
    LISTENERS.with_borrow(|entries| !entries.is_empty())
}

fn subscribe(on: bool) -> Result<(), E> {
    // Standalone discovery has no queue. A resident needs a live route.
    if crate::general::stays() {
        service(Op::Subscribe, PATH, Value::Bool(on)).map_err(|code| code as E)?;
    }
    Ok(())
}

struct Job {
    id: Id,
    data: Source,
    warnings: Vec<Vec<String>>,
}

struct Session {
    id: Id,
    project: String,
    jobs: Vec<Job>,
    current: Option<usize>,
    frame: Option<(Id, Fields)>,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static NEXT: Cell<Id> = const { Cell::new(0) };
}

fn next_id() -> Id {
    NEXT.with(|n| {
        let new = n.get().checked_add(1).unwrap_or(1);
        n.set(new);
        new
    })
}

enum Notice {
    Start,
    Item(Id),
    Frame(Id, Id),
    Log(Id, bool, String),
    End(Id, ae::AEGP_RQM_FinishedStatus),
    Finish,
}

/// Do not borrow the session or registration list during foreign calls.
/// A callback can query any item or remove itself or another listener.
fn notify(session: Id, event: Notice) {
    let entries = LISTENERS.with_borrow(Clone::clone);
    for (plugin, data, block) in entries {
        if !LISTENERS.with_borrow(|list| list.iter().any(|e| (e.0, e.1) == (plugin, data))) {
            continue;
        }
        let mut context = ae::AEGP_RQM_BasicData {
            pica_basicP: crate::host::suites(),
            aegp_plug_id: plugin,
            aegp_refconPV: data,
        };
        // SAFETY: the plug-in stays loaded for the life of this process.
        // Each callback receives the original context and a live session.
        unsafe {
            match event {
                Notice::Start => {
                    if let Some(call) = block.AEGP_RQM_RenderJobStarted {
                        call(&mut context, session);
                    }
                }
                Notice::Item(i) => {
                    if let Some(call) = block.AEGP_RQM_RenderJobItemStarted {
                        call(&mut context, session, i);
                    }
                }
                Notice::Frame(i, n) => {
                    if let Some(call) = block.AEGP_RQM_RenderJobItemUpdated {
                        call(&mut context, session, i, n);
                    }
                }
                Notice::Log(i, error, ref line) => {
                    if let Some(log) = block.AEGP_RQM_RenderJobItemReportLog {
                        let text = utf16_handle(line);
                        log(&mut context, session, i, error.into(), text);
                        let _ = take_flat(text);
                    }
                }
                Notice::End(i, status) => {
                    if let Some(call) = block.AEGP_RQM_RenderJobItemEnded {
                        call(&mut context, session, i, status);
                    }
                }
                Notice::Finish => {
                    if let Some(call) = block.AEGP_RQM_RenderJobEnded {
                        call(&mut context, session);
                    }
                }
            }
        }
    }
}

impl Session {
    fn apply(&mut self, update: Update) -> Option<Notice> {
        if let Update::Item(key) = update {
            let at = self.jobs.iter().position(|job| job.data.key == key)?;
            self.current = Some(at);
            return Some(Notice::Item(self.jobs[at].id));
        }
        if matches!(update, Update::Finish) {
            return Some(Notice::Finish);
        }
        let job = self.jobs.get_mut(self.current?)?;
        let i = job.id;
        let status = match update {
            Update::Frame(module, number, w, h) => {
                job.data.outputs.get(module)?;
                let f = next_id();
                let mut fields = vec![
                    ("Output Module".to_owned(), module.to_string()),
                    ("Width".to_owned(), w.to_string()),
                    ("Height".to_owned(), h.to_string()),
                ];
                if let Some(n) = number {
                    fields.push(("Frame".to_owned(), n.to_string()));
                }
                self.frame = Some((f, fields));
                return Some(Notice::Frame(i, f));
            }
            Update::Warning(module, line) => {
                let warnings = job.warnings.get_mut(module)?;
                if warnings.contains(&line) {
                    return None;
                }
                warnings.push(line.clone());
                return Some(Notice::Log(i, false, line));
            }
            Update::Done => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_SUCCEEDED,
            Update::Stopped => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_ABORTED,
            Update::Failed(_) => ae::AEGP_RQM_FinishedStatus_AEGP_RQM_FinishedStatus_ERRED,
            _ => return None,
        };
        Some(Notice::End(i, status as _))
    }

    fn item(&self, i: Id) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == i)
    }

    fn frame(&self, i: Id, f: Id) -> Option<&Fields> {
        let (id, fields) = self.frame.as_ref()?;
        (*id == f && self.jobs.get(self.current?)?.id == i).then_some(fields)
    }
}

fn accept(update: Update) {
    if let Update::Begin(project, items) = update {
        let id = next_id();
        let jobs = items
            .into_iter()
            .map(|data| Job {
                id: next_id(),
                warnings: vec![Vec::new(); data.outputs.len()],
                data,
            })
            .collect();
        SESSION.set(Some(Session {
            id,
            project,
            jobs,
            current: None,
            frame: None,
        }));
        notify(id, Notice::Start);
        return;
    }
    let failure = if let Update::Failed(ref cause) = update {
        Some(cause.clone())
    } else {
        None
    };
    let event = SESSION.with_borrow_mut(|state| {
        let job = state.as_mut()?;
        Some((job.id, job.apply(update)?))
    });
    let Some((id, event)) = event else {
        return;
    };
    if let (Some(line), Notice::End(item, _)) = (failure, &event) {
        notify(id, Notice::Log(*item, true, line));
    }
    let finish = matches!(event, Notice::Finish);
    let ended = matches!(event, Notice::End(..));
    notify(id, event);
    SESSION.with_borrow_mut(|state| {
        if finish {
            *state = None;
        } else if let Some(job) = state {
            job.frame = None;
            if ended {
                job.current = None;
            }
        }
    });
}

/// Drain one bounded chunk per tick, leaving time for idle and menu hooks.
pub(crate) fn deliver() -> bool {
    for _ in 0..32 {
        if !listening() {
            return false;
        }
        let Ok((data, _)) = service(Op::Read, PATH, Value::Null) else {
            return false;
        };
        if data.is_null() {
            return false;
        }
        let Some(update) = update_from(&data) else {
            SESSION.set(None);
            return false;
        };
        accept(update);
    }
    true
}

fn read(s: Id, get: impl FnOnce(&Session) -> Option<()>) -> E {
    SESSION.with_borrow(|state| {
        state
            .as_ref()
            .filter(|v| v.id == s)
            .and_then(get)
            .map_or_else(bad, |()| ok())
    })
}

fn at<T>(entries: &[T], index: Long) -> Option<&T> {
    entries.get(usize::try_from(index).ok()?)
}

unsafe fn pair(entries: &Fields, index: Long, name: *mut Mem, value: *mut Mem) -> Option<()> {
    let (k, v) = at(entries, index)?;
    if !name.is_null() && name == value {
        return None;
    }
    // SAFETY: either output handle may be omitted. Both belong to the caller.
    unsafe {
        if let Some(out) = name.as_mut() {
            *out = utf16_handle(k);
        }
        if let Some(out) = value.as_mut() {
            *out = utf16_handle(v);
        }
    }
    Some(())
}

unsafe extern "C" fn project_name(s: Id, out: *mut Mem) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        if let Some(h) = out.as_mut() {
            *h = utf16_handle(&q.project);
        }
        Some(())
    })
}

unsafe extern "C" fn app_version(s: Id, out: *mut Mem) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |_| unsafe {
        if let Some(h) = out.as_mut() {
            *h = utf16_handle(env!("CARGO_PKG_VERSION"));
        }
        Some(())
    })
}

unsafe extern "C" fn num_items(s: Id, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = q.jobs.len().try_into().ok()?;
        Some(())
    })
}

unsafe extern "C" fn job_id(s: Id, index: Long, out: *mut Id) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = at(&q.jobs, index)?.id;
        Some(())
    })
}

unsafe extern "C" fn num_outputs(s: Id, i: Id, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = q.item(i)?.data.outputs.len().try_into().ok()?;
        Some(())
    })
}

unsafe extern "C" fn num_settings(s: Id, i: Id, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = q.item(i)?.data.settings.len().try_into().ok()?;
        Some(())
    })
}

unsafe extern "C" fn setting(s: Id, i: Id, index: Long, name: *mut Mem, value: *mut Mem) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        pair(&q.item(i)?.data.settings, index, name, value)
    })
}

unsafe extern "C" fn num_output_settings(s: Id, i: Id, module: Long, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = at(&q.item(i)?.data.outputs, module)?
            .0
            .len()
            .try_into()
            .ok()?;
        Some(())
    })
}

unsafe extern "C" fn output_setting(
    s: Id,
    i: Id,
    module: Long,
    index: Long,
    name: *mut Mem,
    value: *mut Mem,
) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        pair(&at(&q.item(i)?.data.outputs, module)?.0, index, name, value)
    })
}

unsafe extern "C" fn num_warnings(s: Id, i: Id, module: Long, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = at(&q.item(i)?.warnings, module)?.len().try_into().ok()?;
        Some(())
    })
}

unsafe extern "C" fn warning(s: Id, i: Id, module: Long, index: Long, out: *mut Mem) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        let text = at(at(&q.item(i)?.warnings, module)?, index)?;
        if let Some(h) = out.as_mut() {
            *h = utf16_handle(text);
        }
        Some(())
    })
}

unsafe extern "C" fn num_output_properties(s: Id, i: Id, module: Long, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = at(&q.item(i)?.data.outputs, module)?
            .1
            .len()
            .try_into()
            .ok()?;
        Some(())
    })
}

unsafe extern "C" fn output_property(
    s: Id,
    i: Id,
    module: Long,
    index: Long,
    name: *mut Mem,
    value: *mut Mem,
) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        pair(&at(&q.item(i)?.data.outputs, module)?.1, index, name, value)
    })
}

unsafe extern "C" fn num_frame_properties(s: Id, i: Id, f: Id, out: *mut Long) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe {
        *out.as_mut()? = q.frame(i, f)?.len().try_into().ok()?;
        Some(())
    })
}

unsafe extern "C" fn frame_property(
    s: Id,
    i: Id,
    f: Id,
    index: Long,
    name: *mut Mem,
    value: *mut Mem,
) -> E {
    // SAFETY: the suite caller supplies writable outputs for this call.
    read(s, |q| unsafe { pair(q.frame(i, f)?, index, name, value) })
}

unsafe extern "C" fn thumbnail(
    s: Id,
    i: Id,
    f: Id,
    width: *mut Long,
    height: *mut Long,
    out: *mut Mem,
) -> E {
    if width.is_null()
        || height.is_null()
        || width == height
        || read(s, |q| q.frame(i, f).map(|_| ())) != ok()
    {
        return bad();
    }
    // SAFETY: the caller passes two distinct in/out dimensions and an optional result.
    let (w, h) = unsafe { (*width, *height) };
    if w <= 0 || h <= 0 {
        return bad();
    }
    let (size, image) = match service(Op::Frame, PATH, Value::from([w, h])) {
        Ok((size, Some(buffer))) => (size, buffer),
        Err(code) => return code as E,
        _ => return bad(),
    };
    let Ok([x, y]) = serde_json::from_value::<[Long; 2]>(size) else {
        return bad();
    };
    if !(1..=w).contains(&x)
        || !(1..=h).contains(&y)
        || !image.starts_with(&[0xff, 0xd8])
        || !image.ends_with(&[0xff, 0xd9])
    {
        return bad();
    }
    // SAFETY: transfer a private block, never the temporary frame mapping.
    unsafe {
        *width = x;
        *height = y;
        if let Some(h) = out.as_mut() {
            *h = new_block(image.to_vec());
        }
    }
    ok()
}

pub(crate) fn monitor_suite(version: i32) -> Option<*const c_void> {
    static TABLES: Tables = Mutex::new(Vec::new());
    let given = table![
        ("AEGP_RegisterListener", register_listener, unsafe extern "C" fn(ae::AEGP_PluginID, ae::AEGP_RQM_Refcon, *const ae::AEGP_RQM_FunctionBlock1) -> E),
        ("AEGP_DeregisterListener", remove_listener, unsafe extern "C" fn(ae::AEGP_PluginID, ae::AEGP_RQM_Refcon) -> E),
        ("AEGP_GetProjectName", project_name, unsafe extern "C" fn(Id, *mut Mem) -> E),
        ("AEGP_GetAppVersion", app_version, unsafe extern "C" fn(Id, *mut Mem) -> E),
        ("AEGP_GetNumJobItems", num_items, unsafe extern "C" fn(Id, *mut Long) -> E),
        ("AEGP_GetJobItemID", job_id, unsafe extern "C" fn(Id, Long, *mut Id) -> E),
        ("AEGP_GetNumJobItemOutputModules", num_outputs, unsafe extern "C" fn(Id, Id, *mut Long) -> E),
        ("AEGP_GetNumJobItemRenderSettings", num_settings, unsafe extern "C" fn(Id, Id, *mut Long) -> E),
        ("AEGP_GetJobItemRenderSetting", setting, unsafe extern "C" fn(Id, Id, Long, *mut Mem, *mut Mem) -> E),
        ("AEGP_GetNumJobItemOutputModuleSettings", num_output_settings, unsafe extern "C" fn(Id, Id, Long, *mut Long) -> E),
        ("AEGP_GetJobItemOutputModuleSetting", output_setting, unsafe extern "C" fn(Id, Id, Long, Long, *mut Mem, *mut Mem) -> E),
        ("AEGP_GetNumJobItemOutputModuleWarnings", num_warnings, unsafe extern "C" fn(Id, Id, Long, *mut Long) -> E),
        ("AEGP_GetJobItemOutputModuleWarning", warning, unsafe extern "C" fn(Id, Id, Long, Long, *mut Mem) -> E),
        ("AEGP_GetNumJobItemOutputModuleProperties", num_output_properties, unsafe extern "C" fn(Id, Id, Long, *mut Long) -> E),
        ("AEGP_GetJobItemOutputModuleProperty", output_property, unsafe extern "C" fn(Id, Id, Long, Long, *mut Mem, *mut Mem) -> E),
        ("AEGP_GetNumJobItemFrameProperties", num_frame_properties, unsafe extern "C" fn(Id, Id, Id, *mut Long) -> E),
        ("AEGP_GetJobItemFrameProperty", frame_property, unsafe extern "C" fn(Id, Id, Id, Long, *mut Mem, *mut Mem) -> E),
        ("AEGP_GetJobItemFrameThumbnail", thumbnail, unsafe extern "C" fn(Id, Id, Id, *mut Long, *mut Long, *mut Mem) -> E),
    ];
    by_name(ae::kAEGPRenderQueueMonitorSuite, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;

    fn start() -> (Id, Id) {
        let data = Source {
            key: 77,
            settings: vec![("Quality".into(), "Best".into())],
            outputs: vec![
                (vec![], vec![]),
                (vec![("Format".into(), "TIFF".into())], vec![]),
            ],
        };
        accept(Update::Begin("项目.bae".into(), vec![data]));
        accept(Update::Item(77));
        SESSION.with_borrow(|slot| {
            let q = slot.as_ref().unwrap();
            (q.id, q.jobs[0].id)
        })
    }

    #[test]
    fn raw_settings_are_formatted_only_for_the_listener() {
        use serde_json::json;
        let mut data = json!(["begin","queue.bae",[
            [9,"A",37,39,{"Quality":2,"Resolution":{"x":2,"y":3}},
              [["frame.png",true,"PNG",{"Channels":1,"Audio Sample Rate":48000,
               "Resize":false, "Resize to":{"x":0,"y":0},"Output File Info":null}]]]
        ]]);
        let Some(Update::Begin(_, items)) = update_from(&data) else {
            panic!()
        };
        let item = &items[0];
        let field = |key: &str, s: &str| (key.to_owned(), s.to_owned());
        assert!(item.settings.contains(&field("Quality", "Best")));
        assert!(item.settings.contains(&field("Resolution", "2 x 3")));
        assert!(item.settings.contains(&field("Start Frame", "37")));
        let (options, props) = &item.outputs[0];
        assert!(options.contains(&field("Audio Sample Rate", "48 kHz")));
        assert!(options.contains(&field("Channels", "RGB + Alpha")));
        assert!(options.contains(&field("Format", "PNG")));
        assert!(
            !options
                .iter()
                .any(|(key, _)| key == "Resize to" || key == "Output File Info")
        );
        assert!(props.contains(&field("File Name", "frame.png")));
        data[2][0][4]["Quality"] = json!(7);
        assert!(update_from(&data).is_none());
    }

    #[test]
    fn monitor_bounds_ownership_and_expiry() {
        let (s, i) = start();
        let mut h = null_mut();
        let mut count = -1;
        // SAFETY: all non-null out pointers are ours, used during this session.
        unsafe {
            assert_eq!(project_name(s, null_mut()), 0);
            assert_eq!(app_version(s, null_mut()), 0);
            assert_ne!(num_items(s, null_mut()), 0);
            assert_ne!(num_items(s + 1, &mut count), 0);
            assert_eq!(count, -1);
            assert_ne!(num_outputs(s, i + 1, &mut count), 0);
            assert_eq!(num_outputs(s, i, &mut count), 0);
            assert_eq!(count, 2);
            assert_ne!(output_setting(s, i, -1, 0, &mut h, null_mut()), 0);
            assert_ne!(output_setting(s, i, 1, 1, null_mut(), &mut h), 0);
            assert!(h.is_null());
            assert_eq!(output_setting(s, i, 1, 0, null_mut(), &mut h), 0);
            let block = take_flat(h).unwrap();
            assert_eq!(
                block,
                "TIFF\0"
                    .encode_utf16()
                    .flat_map(u16::to_ne_bytes)
                    .collect::<Vec<_>>()
            );
            assert!(take_flat(h).is_none());
            assert_eq!(project_name(s, &mut h), 0);
            assert_eq!(
                take_flat(h).unwrap(),
                "项目.bae\0"
                    .encode_utf16()
                    .flat_map(u16::to_ne_bytes)
                    .collect::<Vec<_>>()
            );
            let frame = SESSION.with_borrow_mut(|q| {
                q.as_mut()
                    .unwrap()
                    .apply(Update::Frame(1, Some(39), 40, 24))
            });
            let Some(Notice::Frame(_, f)) = frame else {
                panic!()
            };
            assert_eq!(num_frame_properties(s, i, f, &mut count), 0);
            assert_eq!(count, 4);
            assert_ne!(num_frame_properties(s, i, f + 1, &mut count), 0);
            let (mut width, mut height) = (0, 12);
            assert_ne!(thumbnail(s, i, f, &mut width, &mut height, &mut h), 0);
            accept(Update::Warning(1, "gap".into()));
            assert_ne!(num_frame_properties(s, i, f, &mut count), 0);
            accept(Update::Warning(1, "gap".into()));
            assert_eq!(num_warnings(s, i, 0, &mut count), 0);
            assert_eq!(count, 0);
            assert_eq!(num_warnings(s, i, 1, &mut count), 0);
            assert_eq!(count, 1);
            assert_ne!(warning(s, i, 0, 0, null_mut()), 0);
            assert_eq!(warning(s, i, 1, 0, null_mut()), 0);
            assert_eq!(warning(s, i, 1, 0, &mut h), 0);
            assert!(take_flat(h).is_some());
            accept(Update::Stopped);
            accept(Update::Finish);
            assert_ne!(num_items(s, &mut count), 0);
            let (s2, i2) = start();
            assert_ne!(s, s2);
            assert_ne!(i, i2);
            assert_ne!(num_outputs(s2, i, &mut count), 0);
            accept(Update::Failed("encoder".into()));
            accept(Update::Finish);
        }
    }
}
