//! General plug-ins (AEGPs) that stay: AE starts them once, and those that asked for idle
//! time (AEGP_RegisterIdleHook) are called some thirty times a second from then on. That is
//! how FX Console sees its keys, and how others follow the project.
//!
//! Here each has a process of its own, with its own event loop: BAE says what changed (the
//! active comp, the project, whether BAE is in front) and is asked to run their scripts, and
//! nothing of BAE's ever waits for them. ([`crate::general`] has the other kind of them,
//! those that are there for the suites they offer.)

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ipc::{CompInfo, PluginScript, Reply, Request, Runner, RunnerError, ScriptOutcome};
use crate::memory::Watch;

pub mod keys;

/// What a plug-in that stays is told of BAE.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Now {
    /// BAE is the program in front.
    pub front: bool,
    /// Floating panels are temporarily hidden, not closed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden_palettes: bool,
    /// The active comp, if a comp is active.
    pub active_comp: Option<CompInfo>,
    /// Changes whenever the project changes.
    pub stamp: u64,
    /// Changes whenever other things are selected.
    pub selected: u64,
    /// Its interface is in Chinese, else in English.
    #[serde(default)]
    pub chinese: bool,
    /// What BAE acts on itself: for a plug-in that looks at the keyboard nobody presses it.
    #[serde(default)]
    pub kept: Vec<Keys>,
    /// BAE is in a window of the system's, one for files say: it has no idle time then.
    #[serde(default)]
    pub rests: bool,
}

/// A combination of keys, the key by the name it has in BAE's shortcuts (`Space`, `A`, `F5`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    /// Ctrl is held.
    pub ctrl: bool,
    /// Shift is held.
    pub shift: bool,
    /// Alt, or Option, is held.
    pub alt: bool,
    /// Cmd, or the Windows key, is held.
    pub command: bool,
    /// The key itself, by its name.
    pub key: String,
}

/// A command of a plug-in in the menus.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuCommand {
    /// The plug-in's number of it.
    pub id: i32,
    /// What the user reads.
    pub name: String,
    /// Which menu, by AE's number of it (AEGP_MenuID).
    pub menu: i32,
    /// Below AE's command of that number; 0: at the top, -1: at the bottom, -2: by its name.
    pub after: i32,
    /// It can be chosen now.
    pub enabled: bool,
    /// It has a check mark.
    pub checked: bool,
}

/// File formats in registration order. No addresses from the registering process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFormat {
    /// Zero-based index among the modules kept from this plug-in.
    #[serde(default)]
    pub index: usize,
    /// The module's four-byte ID. Multiple modules can share one.
    pub signature: i32,
    /// The plug-in's name for this format.
    pub name: String,
    /// Lowercase input suffixes without a dot.
    pub extensions: Vec<String>,
    /// The output suffix, if any.
    pub creates: Option<String>,
    /// The two words of module capabilities, preserved separately.
    pub flags: [u32; 2],
}

/// A point tracker, identified within its plug-in by its stable match name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracker {
    /// Plug-in label displayed in tracker options.
    pub name: String,
    /// Has a dialog and can flatten its result for the next analysis.
    #[serde(default)]
    pub options: bool,
    /// Stable identifier supplied at registration.
    pub match_name: String,
}

/// What a general plug-in asked for when it was started.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stays {
    /// Analysis has its own process and lifetime, independent of idle hooks.
    #[serde(default)]
    pub trackers: Option<Vec<Tracker>>,
    /// There is a queue listener, even if the plug-in has no idle hook.
    #[serde(default)]
    pub monitors: Option<bool>,
    /// Update-menu callbacks can run before the first command. Missing in older scans.
    #[serde(default)]
    pub menu_updates: Option<bool>,
    /// Idle time.
    pub idle: bool,
    /// Its commands in the menus.
    pub commands: Vec<MenuCommand>,
    /// None in the cache from before runners reported file formats.
    #[serde(default)]
    pub formats: Option<Vec<FileFormat>>,
}

impl Stays {
    /// An idle hook, menu update hook or queue listener keeps the general plug-in alive.
    pub fn resident(&self) -> bool {
        self.idle || self.monitors == Some(true) || self.menu_updates == Some(true)
    }
}

/// A batch snapshot. The listener must not see the next project's settings.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct QueueTask {
    /// Queue item ID.
    pub id: u64,
    /// Render settings as displayed in the queue.
    pub settings: Vec<(String, String)>,
    /// Enabled output modules, in render order.
    pub outputs: Vec<QueueModule>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
/// Settings and warnings for one destination of a queued render.
pub struct QueueModule {
    /// Output settings as displayed in the queue.
    pub settings: Vec<(String, String)>,
    /// Path and file name templates at batch start.
    pub properties: Vec<(String, String)>,
    /// Warnings recorded so far.
    pub warnings: Vec<String>,
}

/// Queue progress in order, as seen by a resident plug-in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum QueueEvent {
    /// The snapshot taken at the beginning of a batch.
    Begin {
        /// Unique within this application process.
        session: u64,
        /// Name of the project file when the user chose Render.
        project: String,
        /// Queued items in render order.
        items: Vec<QueueTask>,
    },
    /// A job in this batch began rendering.
    Started(u64),
    /// A warning produced by one output module.
    Warning {
        /// Queue item ID.
        item: u64,
        /// Zero-based index among the job's enabled outputs.
        module: usize,
        /// Renderer message.
        text: String,
    },
    /// An update from the renderer. Progress updates can be coalesced.
    Frame {
        /// Queue item ID.
        item: u64,
        /// Number of completed frames.
        done: usize,
        /// Number of frames expected by the renderer.
        total: usize,
        /// Output frame number and comp time, including range and rate overrides.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<(i64, bae_model::Time)>,
        /// Bounded ARGB preview of this exact output, absent for audio or skipped files.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thumbnail: Option<(u32, u32, Vec<u8>)>,
    },
    /// This job has a final status.
    Finished {
        /// Queue item ID.
        item: u64,
        /// How it ended.
        status: End,
    },
    /// No more events belong to this batch.
    End,
}

/// Final state of one queue item.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum End {
    /// Rendered successfully.
    Done,
    /// The user stopped rendering.
    Stopped,
    /// The renderer reported this failure.
    Failed(String),
}

/// The queue thread sends to the relay without waiting for a plug-in or the UI.
#[derive(Clone)]
pub struct Listener(Sender<Event>);

impl Listener {
    /// Relay one notification in order, unless this process has exited.
    pub fn send(&self, event: Arc<QueueEvent>) {
        let _ = self.0.send(Event::Queue(event));
    }
}

/// What BAE does for one of them, on a thread of its own.
pub trait Serves: Send + 'static {
    /// Runs a script of its (AEGP_ExecuteScript).
    fn script(&mut self, asked: &PluginScript) -> ScriptOutcome;
    /// Its commands in the menus are others now.
    fn commands(&mut self, all: Vec<MenuCommand>);
    /// Visible workspace panels and their keyboard focus.
    fn open_panels(&mut self, _panels: Vec<(String, bool)>) {}
    /// A menu process checked its own windows between commands.
    fn menu_window(&mut self, _open: bool) {}
    /// On Windows: brings `window` of process `process` in front of BAE's.
    fn in_front(&mut self, process: u32, window: usize);
    /// It is no longer there: it crashed, or was stopped.
    fn ended(self, why: RunnerError);
}

/// One that stays. It ends when this goes.
pub struct Resident {
    tell: Sender<Event>,
    process: u32,
}

/// A command in the menus or a panel requested by the same installed effect.
pub enum Choice {
    /// A menu command identifier.
    Command(i32),
    /// A registered panel name.
    Panel(String),
}

enum Event {
    Queue(Arc<QueueEvent>),
    Said(std::io::Result<Vec<u8>>),
    Now(Box<Now>),
    Chosen(Choice),
    CheckMenuWindow,
    /// [`Resident`] is gone.
    End,
}

/// How often the memory of one is looked at.
const LOOKS: Duration = Duration::from_secs(5);

impl Resident {
    /// `runner`, whose plug-in was started with [`Runner::stay`].
    pub fn new(mut runner: Runner, serves: impl Serves) -> Result<Resident, RunnerError> {
        let start = |e: std::io::Error| RunnerError::Start(e.to_string());
        let (tell, events) = channel();
        let replies = runner.take_replies();
        let said = tell.clone();
        std::thread::Builder::new()
            .name("bae-aex-stays-says".into())
            .spawn(move || {
                while let Ok(message) = replies.recv() {
                    let end = message.is_err();
                    if said.send(Event::Said(message)).is_err() || end {
                        break;
                    }
                }
            })
            .map_err(start)?;
        let process = runner.pid();
        std::thread::Builder::new()
            .name("bae-aex-stays".into())
            .spawn(move || {
                let mut serves = serves;
                let mut watch = Watch::default();
                let why = loop {
                    let done = match events.recv_timeout(LOOKS) {
                        Ok(Event::Said(message)) => said_by(&mut runner, message, &mut serves),
                        Ok(Event::Now(now)) => runner.tell(&Request::Now(*now)),
                        Ok(Event::Queue(event)) => runner.tell(&Request::Queue(event)),
                        Ok(Event::Chosen(Choice::Command(id))) => {
                            runner.tell(&Request::Command(id))
                        }
                        Ok(Event::Chosen(Choice::Panel(name))) => {
                            runner.tell(&Request::TogglePanel(name))
                        }
                        Ok(Event::CheckMenuWindow) => runner.tell(&Request::CheckMenuWindow),
                        Ok(Event::End) | Err(RecvTimeoutError::Disconnected) => return,
                        Err(RecvTimeoutError::Timeout) => runner.looked_at(&mut watch),
                    };
                    if let Err(why) = done {
                        break why;
                    }
                };
                drop(runner);
                serves.ended(why);
            })
            .map_err(start)?;
        Ok(Resident { tell, process })
    }

    /// Tells it what is now.
    pub fn tell(&self, now: Now) {
        // (Its end was reported.)
        let _ = self.tell.send(Event::Now(Box::new(now)));
    }

    /// The user chose its command `id`.
    pub fn choose(&self, id: i32) {
        self.act(Choice::Command(id));
    }

    /// The effect and its panels share one resident.
    pub fn act(&self, choice: Choice) {
        if self.tell.send(Event::Chosen(choice)).is_err() {
            tracing::warn!("AE plug-in command not delivered: the resident has ended");
        }
    }

    /// Ask whether the resident still has a window before retiring its menu process.
    pub fn check_menu_window(&self) {
        let _ = self.tell.send(Event::CheckMenuWindow);
    }

    /// A relay for a plug-in that registered a queue listener.
    pub fn listener(&self) -> Listener {
        Listener(self.tell.clone())
    }

    /// Its process.
    pub fn process(&self) -> u32 {
        self.process
    }
}

impl Drop for Resident {
    fn drop(&mut self) {
        let _ = self.tell.send(Event::End);
    }
}

/// Does what the plug-in asks for in `message`.
fn said_by(
    runner: &mut Runner,
    message: std::io::Result<Vec<u8>>,
    serves: &mut impl Serves,
) -> Result<(), RunnerError> {
    let Some(reply) = runner.unasked(message)? else {
        return Ok(());
    };
    match reply {
        Reply::Script(asked) => {
            let (result, stamp) = serves.script(&asked);
            runner.tell(&Request::ScriptDone { result, stamp })
        }
        Reply::Commands(all) => {
            serves.commands(all);
            Ok(())
        }
        Reply::OpenPanels(panels) => {
            serves.open_panels(panels);
            Ok(())
        }
        Reply::MenuWindow(open) => {
            serves.menu_window(open);
            Ok(())
        }
        Reply::InFront(window) => {
            serves.in_front(runner.pid(), window);
            Ok(())
        }
        other => {
            tracing::debug!("a plug-in that stays said {other:?}");
            Ok(())
        }
    }
}
