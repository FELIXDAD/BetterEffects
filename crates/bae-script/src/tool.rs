//! API 1.2. A replacement has a value-only QuickJS context on its own thread.
//! No script host, module loader, project handles, native callbacks or timers.

use crate::CompiledModule;
use bae_model::BezierPath;
use rquickjs::{CatchResultExt, CaughtError, Context, Function, Module, Runtime};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

const HEAP: usize = 16 << 20;
const LIMIT: Duration = Duration::from_millis(50);
pub const MAX_POINTS: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Line,
    Bezier,
    Point,
    Circle,
    Square,
    Text,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub kind: Kind,
    pub points: Vec<[f64; 2]>,
    pub id: Option<String>,
    pub text: Option<String>,
    pub size: Option<f32>,
}

pub fn valid_draw(draw: &[Mark], guide: bool) -> bool {
    draw.len() <= MAX_POINTS
        && draw.iter().all(|m| {
            let n = match m.kind {
                Kind::Line => 2,
                Kind::Bezier => 4,
                _ => 1,
            };
            m.points.len() == n
                && m.points.iter().flatten().all(|v| {
                    if guide {
                        (0.0..=1.0).contains(v)
                    } else {
                        v.abs() <= 1e9
                    }
                })
                && m.size.is_none_or(|v| (1.0..=128.0).contains(&v))
                && m.id.as_ref().is_none_or(|id| {
                    matches!(m.kind, Kind::Point | Kind::Circle | Kind::Square)
                        && !id.is_empty()
                        && id.len() <= 64
                })
                && match &m.text {
                    Some(s) => m.kind == Kind::Text && !s.is_empty() && s.len() <= 128,
                    None => m.kind != Kind::Text,
                }
        })
}

#[derive(Clone, Copy, Debug, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Cursor {
    #[default]
    Default,
    Crosshair,
    Add,
    Subtract,
    Move,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reply {
    pub draw: Vec<Mark>,
    pub path: Option<BezierPath>,
    pub controls: Option<Value>,
    pub cursor: Cursor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Script,
    Invalid,
    Limit,
    Slow,
    Busy,
}

fn decode(text: &str) -> Result<Reply, Fault> {
    if text.len() > 1 << 20 {
        return Err(Fault::Limit);
    }
    let reply: Reply = serde_json::from_str(text).map_err(|_| Fault::Invalid)?;
    if let Some(p) = &reply.path {
        if p.vertices.len() > MAX_POINTS {
            return Err(Fault::Limit);
        }
        if p.vertices.is_empty()
            || !p.is_consistent()
            || !p.feather.is_empty()
            || p.vertices
                .iter()
                .chain(&p.in_tangents)
                .chain(&p.out_tangents)
                .flatten()
                .any(|v| v.abs() > 1e9)
        {
            return Err(Fault::Invalid);
        }
    } else if reply.controls.is_some() {
        return Err(Fault::Invalid);
    }
    if !valid_draw(&reply.draw, false) {
        return Err(Fault::Invalid);
    }
    Ok(reply)
}

fn runtime() -> rquickjs::Result<Runtime> {
    let rt = Runtime::new()?;
    rt.set_memory_limit(HEAP);
    rt.set_max_stack_size(crate::engine::JS_STACK);
    Ok(rt)
}

/// Resolve the export without evaluating the package, as in prepare_module.
/// Only the bytecode compiled in this process crosses to the worker thread.
pub fn prepare(source: &str) -> Result<CompiledModule, String> {
    if source.len() > 128 << 10 {
        return Err("tool.js exceeds 128 KiB".into());
    }
    let rt = runtime().map_err(|e| e.to_string())?;
    let context = Context::full(&rt).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        let module = Module::declare(ctx.clone(), "tool", source)
            .and_then(|m| CompiledModule::from_module(&m))
            .catch(&ctx)
            .map_err(|e| e.to_string())?;
        let link = || -> rquickjs::Result<()> {
            Module::declare(ctx.clone(), "stop", "throw null")?;
            Module::evaluate(
                ctx.clone(),
                "probe",
                "import 'stop'; import {onEvent} from 'tool'",
            )?
            .finish()
        };
        match link().catch(&ctx) {
            Err(CaughtError::Value(v)) if v.is_null() => Ok(module),
            _ => Err("expected an independent module exporting onEvent".into()),
        }
    })
}

/// The host owns the serial. JavaScript cannot choose which edit to commit.
pub struct Event {
    pub serial: u64,
    pub kind: &'static str,
    pub data: Value,
}

pub struct Answer {
    pub serial: u64,
    pub kind: &'static str,
    pub reply: Reply,
}

#[derive(Default)]
struct Inbox {
    events: VecDeque<Event>,
    closed: bool,
}

impl Inbox {
    fn push(&mut self, e: Event) -> Result<(), Fault> {
        if matches!(e.kind, "move" | "drag")
            && let Some(last) = self.events.back_mut()
            && last.kind == e.kind
        {
            *last = e;
        } else if self.events.len() < 32 {
            self.events.push_back(e);
        } else {
            return Err(Fault::Busy);
        }
        Ok(())
    }
}

type Mailbox = Arc<(Mutex<Inbox>, Condvar)>;

pub struct Runner {
    input: Mailbox,
    answers: mpsc::Receiver<Result<Answer, Fault>>,
}

impl Runner {
    pub fn start(
        module: Arc<CompiledModule>,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self, Fault> {
        let input = Mailbox::default();
        let receiver = input.clone();
        let (output, answers) = mpsc::sync_channel(8);
        std::thread::Builder::new()
            .name("bae-pen".into())
            .spawn(move || {
                let send = |result| {
                    let sent = output.send(result).is_ok();
                    wake();
                    sent
                };
                let mut consecutive = 0;
                loop {
                    let run = process(&module, &receiver, &send, &mut consecutive);
                    match run {
                        Err(Fault::Slow) if consecutive < 3 => continue,
                        Err(fault) => {
                            send(Err(fault));
                        }
                        Ok(()) => {}
                    }
                    break;
                }
            })
            .map_err(|_| Fault::Script)?;
        Ok(Self { input, answers })
    }

    pub fn post(&self, event: Event) -> Result<(), Fault> {
        self.input.0.lock().unwrap().push(event)?;
        self.input.1.notify_one();
        Ok(())
    }

    pub fn poll(&self) -> Result<Option<Answer>, Fault> {
        match self.answers.try_recv() {
            Ok(answer) => answer.map(Some),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(Fault::Script),
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.input.0.lock().unwrap().closed = true;
        self.input.1.notify_one();
    }
}

fn process(
    module: &CompiledModule,
    input: &Mailbox,
    send: &impl Fn(Result<Answer, Fault>) -> bool,
    consecutive: &mut u8,
) -> Result<(), Fault> {
    let rt = runtime().map_err(|_| Fault::Script)?;
    let start = Arc::new(Mutex::new(Instant::now()));
    let clock = start.clone();
    rt.set_interrupt_handler(Some(Box::new(move || {
        clock.lock().unwrap().elapsed() >= LIMIT
    })));
    let context = Context::full(&rt).map_err(|_| Fault::Script)?;
    context.with(|ctx| {
        let init = || -> rquickjs::Result<Function<'_>> {
            ctx.eval::<(), _>(format!(
                "Object.defineProperty(globalThis,'bae',{{value:Object.freeze({{SECOND:{}}})}})",
                bae_model::Time::FLICKS_PER_SECOND
            ))?;
            let (script, registered) = module.load(&ctx)?.eval()?;
            registered.finish::<()>()?;
            script.get("onEvent")
        };
        let on_event = init().map_err(|_| Fault::Script)?;
        loop {
            let mut e = {
                let inbox = input.0.lock().unwrap();
                let mut inbox = input
                    .1
                    .wait_while(inbox, |q| q.events.is_empty() && !q.closed)
                    .unwrap();
                if inbox.closed {
                    Event {
                        serial: 0,
                        kind: "cancel",
                        data: serde_json::json!({}),
                    }
                } else {
                    inbox.events.pop_front().unwrap()
                }
            };
            e.data["type"] = Value::from(e.kind);
            let invoke = || -> rquickjs::Result<Option<String>> {
                let result: rquickjs::Value =
                    on_event.call((ctx.json_parse(e.data.to_string())?,))?;
                if !result.is_object() || result.is_array() || result.is_promise() {
                    return Ok(None);
                }
                ctx.json_stringify(result)?
                    .map(|s| s.to_string())
                    .transpose()
            };
            let now = Instant::now();
            *start.lock().unwrap() = now;
            let response = invoke();
            if e.kind == "cancel" {
                return Ok(());
            }
            if now.elapsed() >= LIMIT {
                *consecutive += 1;
                return Err(Fault::Slow);
            }
            *consecutive = 0;
            let text = response.map_err(|_| Fault::Script)?.ok_or(Fault::Invalid)?;
            let reply = decode(&text)?;
            if !send(Ok(Answer {
                serial: e.serial,
                kind: e.kind,
                reply,
            })) {
                return Ok(());
            }
        }
    })
}
