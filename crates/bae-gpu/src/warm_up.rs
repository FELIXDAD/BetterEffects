//! Work done before its first use — shader compilation, renderers, font and
//! glyph caches, decoders, audio devices, plugins — run in the background as
//! soon as the GPU context exists, so no first action stalls the UI.
//!
//! Modules register tasks in the app registry
//! (`register_arc::<dyn WarmUp>(id, task)`); the app runs them in
//! [`WarmUp::priority`] order on one low-priority thread ([`spawn`]). Code that
//! needs something a task is still preparing must not wait for it on the UI
//! thread (see `bae_render::is_interactive_thread`): it skips the frame and
//! the app repaints when the warm-up is done.

use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::GpuContext;

static RUNNING: AtomicBool = AtomicBool::new(false);

type Redraw = Arc<dyn Fn() + Send + Sync>;
static REDRAW: parking_lot::Mutex<Option<Redraw>> = parking_lot::Mutex::new(None);

/// Sets how the app redraws its viewers when warm-up work finishes (frames
/// drawn without it are incomplete and must be drawn again).
pub fn set_redraw(redraw: impl Fn() + Send + Sync + 'static) {
    *REDRAW.lock() = Some(Arc::new(redraw));
}

/// Asks the app to redraw (after a warm-up task or on-demand preparation
/// finished).
pub fn request_redraw() {
    let redraw = REDRAW.lock().clone();
    if let Some(redraw) = redraw {
        redraw();
    }
}

static PLAYING: AtomicBool = AtomicBool::new(false);
/// When the user last did something ([`since_start`]; 0: not yet).
static TOUCHED: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since the first call, from 1.
fn since_start() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64 + 1
}

/// The app plays, or stopped playing: see [`user_is_busy`].
pub fn set_playing(playing: bool) {
    PLAYING.store(playing, Ordering::Relaxed);
}

/// The user drags, types or scrolls: see [`user_is_busy`].
pub fn note_input() {
    TOUCHED.store(since_start(), Ordering::Relaxed);
}

/// The user plays, or dragged or typed less than a second ago: background
/// work nobody waits for does not start now, it would take processor time from
/// the frames.
pub fn user_is_busy() -> bool {
    const QUIET: u64 = 1000;
    let touched = TOUCHED.load(Ordering::Relaxed);
    PLAYING.load(Ordering::Relaxed) || touched > 0 && since_start() - touched < QUIET
}

/// Waits until [`user_is_busy`] no more: between the steps of background work
/// (never on the UI thread, nor holding what a frame may need).
pub fn give_way() {
    while user_is_busy() {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether the warm-up is still running: first-use work it covers should not
/// be done on the UI thread meanwhile (skip the frame instead). Without the
/// tasks that wait for the user ([`WarmUp::waits`]).
pub fn is_running() -> bool {
    RUNNING.load(Ordering::Acquire)
}

/// One piece of warm-up work.
pub trait WarmUp: Send + Sync {
    /// Shown in the log ("vector renderer", "fonts", "effects").
    fn name(&self) -> &str;

    /// Lower runs first: what the user is likely to touch first.
    fn priority(&self) -> u8 {
        50
    }

    /// It is for something the user may do later: it comes after the others,
    /// and not while the user plays or drags. A long one calls [`give_way`]
    /// between its steps, too.
    fn waits(&self) -> bool {
        false
    }

    /// Does the work (on the warm-up thread).
    fn run(&self, gpu: &Arc<GpuContext>) -> Result<(), String>;
}

/// Runs `tasks` in priority order on a new low-priority thread, those that
/// wait for the user last, logs the time of each and the total, and requests a
/// redraw after each task.
pub fn spawn(gpu: Arc<GpuContext>, mut tasks: Vec<Arc<dyn WarmUp>>) {
    tasks.sort_by_key(|t| (t.waits(), t.priority()));
    RUNNING.store(true, Ordering::Release);
    let spawned = std::thread::Builder::new()
        .name("bae-warm-up".into())
        .spawn(move || {
            lower_priority();
            let start = Instant::now();
            let mut times = Vec::with_capacity(tasks.len());
            for task in &tasks {
                if task.waits() {
                    RUNNING.store(false, Ordering::Release);
                    give_way();
                }
                let t = Instant::now();
                if let Err(e) = task.run(&gpu) {
                    tracing::warn!("warm-up {}: {e}", task.name());
                }
                times.push(format!("{} {:.0?}", task.name(), t.elapsed()));
                request_redraw();
            }
            RUNNING.store(false, Ordering::Release);
            tracing::info!(
                "warm-up done in {:.0?} ({})",
                start.elapsed(),
                times.join(", ")
            );
            request_redraw();
        });
    if let Err(e) = spawned {
        RUNNING.store(false, Ordering::Release);
        tracing::warn!("warm-up thread: {e}");
    }
}

thread_local! {
    static RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Raises the calling thread's priority while `on`, for the frames of a
/// preview someone is waiting for, and sets it back to normal after them
/// (user-initiated QoS on Apple platforms, above normal on Windows). With other
/// programs at work it then keeps the fast cores: at the normal priority a
/// frame took more than twice as long next to a compiler. Still below the UI.
/// Costs nothing while it stays the same.
pub fn raise_priority(on: bool) {
    if RAISED.replace(on) != on {
        #[cfg(target_vendor = "apple")]
        {
            let class = if on {
                libc::qos_class_t::QOS_CLASS_USER_INITIATED
            } else {
                libc::qos_class_t::QOS_CLASS_DEFAULT
            };
            // SAFETY: changes only the calling thread's QoS class.
            unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
        }
        #[cfg(windows)]
        {
            use windows::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
                THREAD_PRIORITY_NORMAL,
            };
            let priority = if on {
                THREAD_PRIORITY_ABOVE_NORMAL
            } else {
                THREAD_PRIORITY_NORMAL
            };
            // SAFETY: GetCurrentThread is the calling thread's pseudo handle.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), priority) };
        }
    }
}

/// Whether the calling thread's priority is raised ([`raise_priority`]): a
/// thread that does part of its work takes the same.
pub fn is_raised() -> bool {
    RAISED.get()
}

/// How the system favours a thread (its QoS class on Apple platforms, nothing elsewhere):
/// whoever does work that another thread waits for takes that one's, or the work goes to the
/// slow cores of a busy computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Favour(u32);

impl Favour {
    /// The calling thread's.
    pub fn here() -> Self {
        #[cfg_attr(not(target_vendor = "apple"), allow(unused_mut))]
        let mut class = 0_u32;
        #[cfg(target_vendor = "apple")]
        // SAFETY: reads the calling thread's class (a `u32`); the relative priority is not
        // asked for.
        unsafe {
            let class = (&raw mut class).cast();
            libc::pthread_get_qos_class_np(libc::pthread_self(), class, std::ptr::null_mut());
        }
        Self(class)
    }

    /// Gives it to the calling thread.
    pub fn take(self) {
        #[cfg(target_vendor = "apple")]
        {
            use libc::qos_class_t::{
                QOS_CLASS_BACKGROUND, QOS_CLASS_DEFAULT, QOS_CLASS_USER_INITIATED,
                QOS_CLASS_USER_INTERACTIVE, QOS_CLASS_UTILITY,
            };
            let classes = [
                QOS_CLASS_USER_INTERACTIVE,
                QOS_CLASS_USER_INITIATED,
                QOS_CLASS_UTILITY,
                QOS_CLASS_BACKGROUND,
            ];
            // (One the system was told nothing of has the default.)
            let class = classes.into_iter().find(|&class| class as u32 == self.0);
            // SAFETY: changes only the calling thread's QoS class.
            unsafe {
                libc::pthread_set_qos_class_self_np(class.unwrap_or(QOS_CLASS_DEFAULT), 0);
            }
        }
    }
}

/// Lowers the calling thread's priority so warm-up does not compete with the UI.
pub fn lower_priority() {
    bae_platform::process::lower_this_thread();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thread that works for another is favoured as that one is.
    #[test]
    fn a_thread_takes_the_favour_of_another() {
        let taken = |favour: Favour| {
            let took = std::thread::spawn(move || {
                favour.take();
                Favour::here()
            });
            took.join().unwrap()
        };
        std::thread::spawn(move || {
            raise_priority(true);
            let raised = Favour::here();
            assert_eq!(taken(raised), raised);
            lower_priority();
            let lowered = Favour::here();
            assert_eq!(taken(lowered), lowered);
            assert_eq!(raised == lowered, !cfg!(target_vendor = "apple"));
        })
        .join()
        .unwrap();
    }

    /// Playing holds background work back until it ends, input for a second.
    #[test]
    fn background_work_gives_way_to_the_user() {
        let waited = |until: &dyn Fn()| {
            let start = Instant::now();
            std::thread::scope(|scope| {
                let work = scope.spawn(give_way);
                std::thread::sleep(Duration::from_millis(250));
                assert!(!work.is_finished(), "the user is busy");
                until();
                work.join().unwrap();
            });
            start.elapsed()
        };
        assert!(!user_is_busy());
        give_way();
        set_playing(true);
        waited(&|| set_playing(false));
        note_input();
        let took = waited(&|| {});
        assert!(took >= Duration::from_millis(900), "{took:?}");
        assert!(!user_is_busy());
    }
}
