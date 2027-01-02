//! A resident's native hooks must run serially on its event thread. Do not start
//! another call on timeout. Coalesce pending updates and back off once it returns.

use bae_aex_host::activity::{Activity, LIMIT};
use std::cell::Cell;
use std::path::Path;
use std::time::{Duration, Instant};

static ACTIVE: Activity = Activity::idle();

pub(super) fn watch(plugin: &Path) {
    let name = plugin
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if let Err(error) = std::thread::Builder::new()
        .name("bae-resident-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if let Some((phase, _)) = ACTIVE.overdue(Instant::now()) {
                    eprintln!("bae-aex-runner: resident {name:?} stalled for 3s in {phase}");
                }
            }
        })
    {
        eprintln!("bae-aex-runner: resident watchdog unavailable: {error}");
    }
}

#[derive(Clone, Copy, Default)]
struct Delay {
    next: Option<Instant>,
    pause: Duration,
}

impl Delay {
    fn ready(self, now: Instant) -> bool {
        self.next.is_none_or(|next| now >= next)
    }

    fn finished(self, begin: Instant, end: Instant) -> Self {
        if end.duration_since(begin) < LIMIT {
            return Self::default();
        }
        let pause = (self.pause * 2).clamp(LIMIT, Duration::from_secs(60));
        Self {
            next: Some(end + pause),
            pause,
        }
    }
}

thread_local! {
    static DELAY: Cell<Delay> = Cell::default();
}

pub(super) fn ready() -> bool {
    DELAY.get().ready(Instant::now())
}

pub(super) fn run(phase: &'static str, call: impl FnOnce()) {
    let start = Instant::now();
    let _step = ACTIVE.enter(phase, "");
    call();
    DELAY.set(DELAY.get().finished(start, Instant::now()));
}

#[test]
fn resident_delay_skips_a_slow_hook_then_recovers_without_reentry() {
    let mut time = Instant::now();
    let mut delay = Delay::default();
    for seconds in [3, 6, 12, 24, 48, 60, 60] {
        assert!(delay.ready(time));
        delay = delay.finished(time, time + LIMIT);
        time += LIMIT;
        assert!(!delay.ready(time));
        time += Duration::from_secs(seconds);
        assert!(!delay.ready(time - Duration::from_millis(1)));
    }
    assert!(delay.ready(time));
    delay = delay.finished(time, time);
    assert!(delay.ready(time));
    assert_eq!(delay.finished(time, time + LIMIT).pause, LIMIT);
}
