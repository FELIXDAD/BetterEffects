//! Report one slow step without polling the thread that may be blocked.
//! One writer (the event loop), one reader (the watchdog). No lock spans a call.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the same step can run without a progress report.
pub const LIMIT: Duration = Duration::from_secs(3);

/// Current work on an event thread, including nested work.
pub struct Activity(Mutex<Option<Step>>);

struct Step {
    started: Instant,
    phase: &'static str,
    name: Box<str>,
    reported: bool,
}

/// Restores the parent step when the nested operation returns.
#[must_use]
pub struct Entered<'a>(&'a Activity, Option<Step>);

impl Activity {
    /// An event loop waiting for input.
    pub const fn idle() -> Self {
        Self(Mutex::new(None))
    }

    /// Start timing this step. Only the event thread may enter steps.
    pub fn enter(&self, phase: &'static str, name: &str) -> Entered<'_> {
        let step = Step {
            started: Instant::now(),
            phase,
            name: name.rsplit(['/', '\\']).next().unwrap_or("").into(),
            reported: false,
        };
        Entered(
            self,
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .replace(step),
        )
    }

    /// Report a step at most once while it is blocked.
    pub fn overdue(&self, now: Instant) -> Option<(&'static str, Box<str>)> {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let step = current.as_mut()?;
        if step.reported || now.duration_since(step.started) < LIMIT {
            return None;
        }
        step.reported = true;
        Some((step.phase, step.name.clone()))
    }
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        // Returning from nested code is progress in the enclosing operation.
        if let Some(parent) = &mut self.1 {
            parent.started = Instant::now();
        }
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = self.1.take();
    }
}

#[test]
fn watchdog_names_only_the_stalled_step_once_and_ignores_sleeping_event_loops() {
    let activity = Activity::idle();
    let later = || Instant::now() + LIMIT;
    let event = activity.enter("event", "");
    {
        let _script = activity.enter("panel", "private/path\\button.jsx");
        assert_eq!(activity.overdue(Instant::now()), None);
        assert_eq!(
            activity.overdue(later()),
            Some(("panel", "button.jsx".into()))
        );
        assert_eq!(activity.overdue(later()), None);
    }
    assert_eq!(activity.overdue(Instant::now()), None);
    assert_eq!(activity.overdue(later()), Some(("event", "".into())));
    drop(event);
    assert_eq!(activity.overdue(later()), None);
}
