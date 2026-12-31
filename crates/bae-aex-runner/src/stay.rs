//! A general plug-in that stays ([`bae_aex_host::stay`]): the process is its own from its
//! start to BAE's end. The main thread runs the system's event loop, as AE's does, with a
//! timer for the idle hooks; BAE's messages come in on another thread.
//!
//! The plug-in is written for a process it shares with AE. What it finds out about the
//! program itself is true of BAE's: whether it is in front, which window has the keyboard
//! ([`app`]). A window of its own that is to have the keyboard gets it, and BAE gets it back
//! when that window is gone.

use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bae_aex_host::ipc::{Reply, Request};
use bae_aex_host::stay::{Now, Stays};
use bae_ipc::read_message;

use crate::{aegp, general};

#[cfg(target_os = "macos")]
#[path = "stay/mac.rs"]
mod app;
#[cfg(windows)]
#[path = "stay/windows.rs"]
mod app;
mod keys;
pub(crate) mod program;

/// Between two calls of the idle hooks: AE's come 20 to 50 times a second.
pub const EVERY: Duration = Duration::from_millis(33);

/// How long neither BAE nor the plug-in is in front before the hooks rest: the front changes
/// hands in between.
const RESTS_AFTER: Duration = Duration::from_secs(1);

/// How long the plug-in has to come to an end once BAE is gone.
const ENDS_WITHIN: Duration = Duration::from_secs(5);

#[cfg(any(target_os = "macos", windows))]
pub(crate) use app::Window;

/// Windows of panels are only where BAE runs.
#[cfg(not(any(target_os = "macos", windows)))]
#[derive(Clone, Copy)]
pub(crate) struct Window;

#[cfg(not(any(target_os = "macos", windows)))]
impl Window {
    pub(crate) fn new(_: &str) -> Option<Window> {
        None
    }
    pub(crate) fn handle(self) -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }
    pub(crate) fn view(self) -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }
    pub(crate) fn set_title(self, _: &str) {}
    pub(crate) fn show(self, _: bool) {}
    pub(crate) fn is_shown(self) -> bool {
        false
    }
    pub(crate) fn has_keys(self) -> bool {
        false
    }
    pub(crate) fn float(self, _: bool) {}
}

/// How large a panel's window is at first.
const PANEL: [i32; 2] = [420, 520];

static NOW: Mutex<Option<Now>> = Mutex::new(None);
/// The commands the user chose that did not run yet.
static CHOSEN: Mutex<Vec<i32>> = Mutex::new(Vec::new());
/// BAE or the plug-in was in front at the last tick.
static FRONT: AtomicBool = AtomicBool::new(true);
/// BAE said something new.
static NEW: AtomicBool = AtomicBool::new(false);
static CHECK_WINDOW: AtomicBool = AtomicBool::new(false);
/// BAE is gone.
static OVER: AtomicBool = AtomicBool::new(false);
static END: OnceLock<fn(u8) -> !> = OnceLock::new();

/// Whether BAE is in front, as it said last.
fn bae_in_front() -> bool {
    let now = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    now.as_ref().is_some_and(|now| now.front)
}

/// Whether BAE is in a window of the system's.
fn bae_rests() -> bool {
    let now = NOW.lock().unwrap_or_else(PoisonError::into_inner);
    now.as_ref().is_some_and(|now| now.rests)
}

enum Idle {
    First,
    Running,
    Started(Instant),
}

impl Idle {
    fn due(&self, now: Instant) -> bool {
        match self {
            Self::First => true,
            Self::Running => false,
            Self::Started(at) => now.duration_since(*at) >= EVERY,
        }
    }
}

static IDLE: Mutex<Idle> = Mutex::new(Idle::First);

/// A worker can wake a sleeping timer. A hook asking for its own next
/// turn leaves the request pending for the normal timer instead.
pub(crate) fn wake_for_idle() {
    let due = IDLE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .due(Instant::now());
    if due {
        app::wake();
    }
}

/// Keep the timer alive for at least one interval after calling a hook.
fn idle(front: bool) -> bool {
    let requested = aegp::idle_pending();
    if !front && !requested {
        return false;
    }
    let mut last = IDLE.lock().unwrap_or_else(PoisonError::into_inner);
    // Let ordinary foreground ticks keep their platform timer cadence.
    if requested && !last.due(Instant::now()) {
        return true;
    }
    // Consume a request in front too, so it cannot fire again on blur.
    aegp::wants_idle_time();
    // The effect's own runner already services its idle hooks.
    if EFFECT.with(|module| module.borrow().is_some()) {
        return false;
    }
    *last = Idle::Running;
    drop(last);
    let started = Instant::now();
    aegp::hooks();
    *IDLE.lock().unwrap_or_else(PoisonError::into_inner) = Idle::Started(started);
    true
}

thread_local! {
    static EFFECT: std::cell::RefCell<Option<crate::host::Module>> = const { std::cell::RefCell::new(None) };
}

/// Starts `plugin` and goes on until BAE ends: what BAE says comes through `input`, and what
/// is said to it goes where [`general::Turn::through`] sends it. `owner` is BAE's main window
/// on Windows; `end` ends the process.
pub fn stay(
    plugin: &Path,
    effect: Option<u32>,
    owner: usize,
    mut input: File,
    end: fn(u8) -> !,
) -> ! {
    let _ = END.set(end);
    let (answers, answered) = channel();
    let mut turn = general::turn();
    #[cfg(not(windows))]
    turn.hears(move || answered.recv().ok());
    #[cfg(windows)]
    turn.hears(move || app::wait_for(&answered));
    turn.works(true);
    drop(turn);
    app::begin(owner);
    std::thread::spawn(move || {
        while let Ok(bytes) = read_message(&mut input) {
            match serde_json::from_slice(&bytes) {
                Ok(Request::Now(now)) => {
                    keys::keep(&now.kept);
                    *NOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(now);
                    NEW.store(true, Ordering::Relaxed);
                    app::wake();
                }
                Ok(Request::CheckMenuWindow) => {
                    CHECK_WINDOW.store(true, Ordering::Release);
                    app::wake();
                }
                Ok(Request::Command(id)) => {
                    let mut chosen = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner);
                    chosen.push(id);
                    drop(chosen);
                    app::wake();
                }
                Ok(answer) => {
                    let _ = answers.send(answer);
                    #[cfg(windows)]
                    app::answered();
                }
                Err(e) => eprintln!("bae-aex-runner: bad request: {e}"),
            }
        }
        drop(answers);
        OVER.store(true, Ordering::Relaxed);
        app::wake();
        // (The plug-in may be in the middle of something.)
        std::thread::sleep(ENDS_WITHIN);
        end(1);
    });
    aegp::answers_for_several(true);
    let mut script = |source: &str| {
        if general::asks() {
            return Err("the plug-in waits for another script".into());
        }
        let asked = aegp::script(source);
        match general::turn().ask(&asked) {
            Some(Request::ScriptDone { result, stamp }) => {
                aegp::set_idle_stamp(stamp);
                result
            }
            Some(_) => Err("BAE answered a script with another request".into()),
            None => Err("BAE is gone".into()),
        }
    };
    // The entry point itself may run a script before registering any hooks.
    // It is not idle time: it needs the answer to finish starting.
    let started = aegp::with_scripts(&mut script, || match effect {
        None => general::stay(plugin),
        Some(index) => general::stay_effect(plugin, index).map(|module| EFFECT.set(Some(module))),
    });
    let reply = match started {
        Ok(()) => Reply::Stays(Stays {
            idle: effect.is_none() && aegp::has_idle_hooks(),
            commands: aegp::commands(),
        }),
        Err(e) => Reply::Failed(e),
    };
    general::turn().say(&reply);
    // All of it is idle time: AE's functions are there for the plug-in's windows too.
    aegp::with_idle(None, 0, &mut script, app::run);
    finish()
}

/// BAE is gone: the plug-in's hooks for the end run.
fn finish() -> ! {
    aegp::over();
    drop(EFFECT.take());
    match END.get() {
        Some(end) => end(0),
        None => std::process::exit(0),
    }
}

/// What the timer is to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Again,
    /// Nobody is there to do anything for until BAE says something new ([`app::wake`]).
    Rest,
}

/// Runs the idle hooks, if it is time for them.
fn tick() -> Next {
    static RUNS: AtomicBool = AtomicBool::new(false);
    static QUIET: Mutex<Option<Instant>> = Mutex::new(None);
    // A hook that shows a window and waits for it is in here again and again meanwhile.
    if general::asks() || RUNS.swap(true, Ordering::Relaxed) {
        return Next::Again;
    }
    if OVER.load(Ordering::Relaxed) {
        finish();
    }
    // (What is new waits: BAE says how it is once more when its window is closed.)
    if bae_rests() {
        RUNS.store(false, Ordering::Relaxed);
        return Next::Again;
    }
    if NEW.swap(false, Ordering::Relaxed) {
        let now = NOW.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(now) = now {
            aegp::in_chinese(now.chinese);
            aegp::now(now.active_comp, now.stamp);
        }
        aegp::by_itself(aegp::asked);
    }
    let chosen = std::mem::take(&mut *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner));
    for command in chosen {
        aegp::called();
        aegp::chosen(command);
    }
    if let Some(all) = aegp::changed() {
        general::turn().say(&Reply::Commands(all));
    }
    if CHECK_WINDOW.swap(false, Ordering::Acquire) {
        #[cfg(windows)]
        let open = app::has_window() || bae_aex_host::windows::editor_open();
        #[cfg(target_os = "macos")]
        let open = app::has_window(true);
        #[cfg(not(any(windows, target_os = "macos")))]
        let open = true;
        general::turn().say(&Reply::MenuWindow(open));
    }
    let front = bae_in_front() || app::in_front();
    if FRONT.swap(front, Ordering::Relaxed) != front {
        aegp::float(front);
    }
    let active = idle(front);
    let mut quiet = QUIET.lock().unwrap_or_else(PoisonError::into_inner);
    let next = match (front || active, *quiet) {
        (true, _) => {
            *quiet = None;
            Next::Again
        }
        (false, None) => {
            *quiet = Some(Instant::now());
            Next::Again
        }
        (false, Some(since)) if since.elapsed() < RESTS_AFTER => Next::Again,
        (false, Some(_)) => {
            *quiet = None;
            Next::Rest
        }
    };
    drop(quiet);
    if front {
        app::hand_over();
    }
    RUNS.store(false, Ordering::Relaxed);
    next
}

#[test]
fn repeated_idle_requests_wait_for_the_normal_timer() {
    let at = Instant::now();
    assert!(Idle::First.due(at));
    assert!(!Idle::Running.due(at + EVERY));
    let last = Idle::Started(at);
    assert!(!last.due(at + EVERY - Duration::from_nanos(1)));
    assert!(last.due(at + EVERY));
}
