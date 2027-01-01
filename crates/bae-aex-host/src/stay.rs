//! General plug-ins (AEGPs) that stay: AE starts them once, and those that asked for idle
//! time (AEGP_RegisterIdleHook) are called some thirty times a second from then on. That is
//! how FX Console sees its keys, and how others follow the project.
//!
//! Here each has a process of its own, with its own event loop: BAE says what changed (the
//! active comp, the project, whether BAE is in front) and is asked to run their scripts, and
//! nothing of BAE's ever waits for them. ([`crate::general`] has the other kind of them,
//! those that are there for the suites they offer.)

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
    /// Open with the public Register Suite 5 (wire version 6) only.
    #[serde(default)]
    pub classic_register: bool,
    /// The module's four-byte ID. Multiple modules can share one.
    pub signature: i32,
    /// The plug-in's name for this format.
    pub name: String,
    /// Lowercase input suffixes without a dot.
    pub extensions: Vec<String>,
    /// Classic Mac file type / creator pairs, independent of suffixes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<[i32; 2]>,
    /// File Import Manager callbacks: bit 0 footage, bit 1 composition.
    #[serde(default)]
    pub import_modes: u8,
    /// Companion suffix, classic file type and creator registered by the module.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auxiliary: Vec<(String, i32, i32)>,
    /// The output suffix, if any.
    pub creates: Option<String>,
    /// An installed file writer with the callbacks for a sequence of frames.
    /// Older caches only know the suffix and cannot authorize a movie export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movie: Option<MovieOutput>,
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

/// A renderer a general plug-in can supply. Function pointers and private
/// state belong to the runner that loaded the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artisan {
    /// Stable, untranslated renderer key.
    pub match_name: String,
    /// Name for the current locale.
    pub name: String,
    /// Registered for the interactive viewer.
    pub interactive: bool,
    /// Major and minor revision of the renderer API.
    pub api: [i16; 2],
    /// Major and minor revision of the renderer.
    pub version: [i16; 2],
    /// The renderer supplies a query callback.
    pub query: bool,
    /// A settings dialog and a way to save its result.
    #[serde(default)]
    pub options: bool,
    /// The renderer supplies its own About dialog.
    #[serde(default)]
    pub about: bool,
}

impl Artisan {
    /// Exact discovery key for reopening a renderer. The prefix has fixed
    /// width, so even names containing punctuation are unambiguous. Neither
    /// localized labels nor dialog capabilities participate in matching.
    pub fn identity(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(9 + self.match_name.len());
        bytes.push(u8::from(self.interactive));
        for part in self.api.into_iter().chain(self.version) {
            bytes.extend_from_slice(&part.to_le_bytes());
        }
        bytes.extend_from_slice(self.match_name.as_bytes());
        bytes
    }
}

/// Plain registration data. The function pointers stay in the runner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MovieOutput {
    /// Width and height limits as declared by the module.
    pub max_size: [i32; 2],
    /// The module registered a format-options callback.
    pub dialog: bool,
    /// The live depth mask can change with the codec and is never cached.
    #[serde(default)]
    pub depths: bool,
    /// The module advertises audio and accepts chunks of interleaved samples.
    #[serde(default)]
    pub audio: bool,
}

/// What a general plug-in asked for when it was started.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stays {
    /// Analysis has its own process and lifetime, independent of idle hooks.
    #[serde(default)]
    pub trackers: Option<Vec<Tracker>>,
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
    /// None for old caches, Some(empty) after a probe that found none.
    #[serde(default)]
    pub artisans: Option<Vec<Artisan>>,
    /// A newer, opaque IO registration was made during startup.
    #[serde(default)]
    pub try_classic: bool,
}

impl Stays {
    /// An update-menu hook has to be available before a command is chosen.
    pub fn resident(&self) -> bool {
        self.idle || self.menu_updates == Some(true)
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

#[cfg(test)]
mod tests {
    use super::MovieOutput;
    use crate::ipc::Depth;

    #[test]
    fn output_dimensions_are_checked_before_allocating_a_world() {
        let mut movie = MovieOutput {
            max_size: [256, 128],
            dialog: false,
            audio: false,
            depths: false,
        };
        for [w, h] in [[1, 1], [64, 34], [65, 33], [256, 128]] {
            assert_eq!(
                movie.argb_bytes([w, h]),
                Some(Depth::Eight.world_bytes(w, h))
            );
        }
        for size in [[0, 1], [1, 0], [1, 129], [257, 1], [u32::MAX, 1]] {
            assert_eq!(movie.argb_bytes(size), None);
        }
        movie.max_size = [0; 2];
        assert_eq!(movie.argb_bytes([1, 33]), Some(64 * 33));
        assert_eq!(movie.argb_bytes([16384, 32768]), None);
        assert_eq!(movie.argb_bytes([u32::MAX, 1]), None);
    }
}
