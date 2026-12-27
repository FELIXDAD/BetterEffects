//! When to begin a window's next picture, so that it is ready just before the
//! display takes it.
//!
//! A display takes a picture at each of its refreshes. One that is begun right
//! after a refresh shows, at the next, where the hand was a whole refresh ago.
//! Drawing without a pause and letting the display take the newest is no better:
//! the newest is often not finished on the GPU when the display looks, those
//! before it are given up by then, and the display shows the old picture once
//! more (28 % of the refreshes, measured on Windows at 144 Hz).
//!
//! So a picture is begun as late as it may be: [`Beat`] learns from what the
//! system says of the last ones ([`Shown`]) when the refreshes are and how long
//! before one a picture has to be begun. One that came too late puts the next
//! earlier at once; many in time let it go later again, a little at a time.

use std::time::{Duration, Instant};

/// What the system says of a window's pictures: they are numbered as they are
/// presented, and the display's refreshes are numbered too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The picture presented last.
    pub presented: u32,
    /// The one the display took last, and at which refresh.
    pub shown: u32,
    pub shown_at: u32,
    /// The newest refresh the system tells of, and when it was.
    pub refresh: u32,
    pub time: Instant,
}

/// Before a refresh there is at least this much left once a picture is ready:
/// the GPU's part of it, and what a timer is late.
const LEAST: Duration = Duration::from_micros(1200);
/// A picture that is ready this long before a refresh can still be in time: one that
/// is begun a little later than it should be is not put off to the next.
const TIGHT: Duration = Duration::from_micros(400);
/// How much earlier a picture is begun after one that came too late.
const EARLIER: Duration = Duration::from_micros(1500);
/// How much later after [`IN_TIME`] that did not.
const LATER: Duration = Duration::from_micros(250);
const IN_TIME: u32 = 48;
/// Where the refreshes are is not known any more after this long without news.
const FORGOTTEN: Duration = Duration::from_millis(400);
/// Pictures whose times count.
const RECENT: usize = 8;

/// See the module documentation.
#[derive(Debug)]
pub struct Beat {
    period: Duration,
    /// Between a picture's being ready to present and the refresh.
    spare: Duration,
    in_time: u32,
    /// How long the last pictures took to be put together.
    took: [Duration; RECENT],
    next: usize,
    /// The pictures the display has not taken yet, and the refresh each was for.
    aimed: Vec<(u32, Instant)>,
    /// The newest refresh a picture was made for.
    given: Option<Instant>,
    /// The refresh the picture begun now is for.
    aim: Option<Instant>,
    last: Option<Shown>,
    late: u64,
}

impl Beat {
    /// For a display with `period` between its refreshes (as it says: the real
    /// one is learned).
    pub fn new(period: Duration) -> Self {
        Self {
            period,
            spare: LEAST * 2,
            in_time: 0,
            took: [Duration::ZERO; RECENT],
            next: 0,
            aimed: Vec::new(),
            given: None,
            aim: None,
            last: None,
            late: 0,
        }
    }

    /// The window is on a display with another `period`.
    pub fn set_period(&mut self, period: Duration) {
        // (What was learned differs from what the display says by far less.)
        let known = self.period.as_secs_f64();
        if (period.as_secs_f64() - known).abs() > 0.02 * known {
            *self = Self::new(period);
        }
    }

    /// Between a refresh and the next.
    pub fn period(&self) -> Duration {
        self.period
    }

    /// How long before a refresh a picture is begun now.
    pub fn lead(&self) -> Duration {
        let longest = self.took.iter().max().copied().unwrap_or_default();
        longest + self.spare
    }

    /// Whether it is known when the refreshes are: pictures come one after another.
    pub fn knows(&self) -> bool {
        self.given.is_some()
    }

    /// Pictures the display took later than they were made for.
    pub fn late(&self) -> u64 {
        self.late
    }

    /// When to begin the next picture, asked at `now`; at once where that is over.
    pub fn begin(&mut self, now: Instant, shown: Option<Shown>) -> Instant {
        self.aim = None;
        let Some(shown) = shown else {
            self.given = None;
            return now;
        };
        self.learn(&shown);
        let since = now.saturating_duration_since(shown.time);
        if since > FORGOTTEN {
            self.aimed.clear();
            self.given = None;
            return now;
        }
        // The first refresh a picture begun now can be ready for, and none that one
        // is made for already.
        let lead = self.lead().min(self.period * 2);
        let least = lead.saturating_sub(self.spare.saturating_sub(TIGHT));
        let mut n = (since + least).as_secs_f64() / self.period.as_secs_f64();
        n = n.ceil();
        let at = |n: f64| shown.time + self.period.mul_f64(n);
        if let Some(given) = self.given {
            while at(n) < given + self.period / 2 {
                n += 1.0;
            }
        }
        let refresh = at(n);
        self.aim = Some(refresh);
        refresh.checked_sub(lead).map_or(now, |at| at.max(now))
    }

    /// The picture begun last was presented, as number `presented`, after it `took`
    /// so long to put together (not counting what was waited for).
    pub fn presented(&mut self, presented: u32, took: Duration) {
        self.took[self.next] = took.min(self.period * 2);
        self.next = (self.next + 1) % RECENT;
        let Some(refresh) = self.aim.take() else {
            return;
        };
        self.given = Some(refresh);
        if self.aimed.len() == RECENT {
            self.aimed.remove(0);
        }
        self.aimed.push((presented, refresh));
    }

    fn learn(&mut self, shown: &Shown) {
        if let Some(last) = self.last.replace(*shown) {
            let count = shown.refresh.wrapping_sub(last.refresh);
            let time = shown.time.saturating_duration_since(last.time);
            if (1..=240).contains(&count) {
                let one = time.as_secs_f64() / f64::from(count);
                let known = self.period.as_secs_f64();
                // (A display with another rate, or a wrong count, is no news of this.)
                if (one - known).abs() < 0.02 * known {
                    let new = known + (one - known) * 0.1;
                    self.period = Duration::from_secs_f64(new);
                }
            }
        }
        let of = |(number, _): &(u32, Instant)| *number == shown.shown;
        let Some(&(_, refresh)) = self.aimed.iter().find(|a| of(a)) else {
            return;
        };
        // (Those before it were given up for it.)
        let newer = |number: u32| number.wrapping_sub(shown.shown) as i32 > 0;
        self.aimed.retain(|(number, _)| newer(*number));
        let ago = (shown.refresh.wrapping_sub(shown.shown_at) as i32).max(0) as u32;
        let Some(taken) = shown.time.checked_sub(self.period * ago.min(1000)) else {
            return;
        };
        if taken > refresh + self.period / 2 {
            self.late += 1;
            self.in_time = 0;
            self.spare = (self.spare + EARLIER).min(self.period);
        } else {
            self.in_time += 1;
            if self.in_time >= IN_TIME {
                self.in_time = 0;
                self.spare = self.spare.saturating_sub(LATER).max(LEAST);
            }
        }
        self.given = self.given.max(Some(taken));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// A display and a GPU that needs `gpu` for a picture after it is presented.
    struct Display {
        start: Instant,
        period: Duration,
        gpu: Duration,
        /// Presented: number, ready at.
        queue: Vec<(u32, Instant)>,
        presented: u32,
        shown: u32,
        shown_at: u32,
        /// Which picture each refresh with a new one took.
        taken: Vec<(u32, u32)>,
    }

    impl Display {
        fn new(period: Duration, gpu: Duration) -> Self {
            Self {
                start: Instant::now(),
                period,
                gpu,
                queue: Vec::new(),
                presented: 0,
                shown: 0,
                shown_at: 0,
                taken: Vec::new(),
            }
        }

        fn refreshes(&self, at: Instant) -> u32 {
            (at.duration_since(self.start).as_secs_f64() / self.period.as_secs_f64()) as u32
        }

        fn time(&self, refresh: u32) -> Instant {
            self.start + self.period * refresh
        }

        /// What the system says at `now`: each refresh took one picture that was ready.
        fn says(&mut self, now: Instant) -> Shown {
            let newest = self.refreshes(now);
            while let Some(&(number, ready)) = self.queue.first() {
                let mut at = self.refreshes(ready) + 1;
                at = at.max(self.shown_at + 1);
                if at > newest {
                    break;
                }
                (self.shown, self.shown_at) = (number, at);
                self.taken.push((number, at));
                self.queue.remove(0);
            }
            Shown {
                presented: self.presented,
                shown: self.shown,
                shown_at: self.shown_at,
                refresh: newest,
                time: self.time(newest),
            }
        }

        fn present(&mut self, at: Instant) -> u32 {
            self.presented += 1;
            let ready = at + self.gpu;
            self.queue.push((self.presented, ready));
            self.presented
        }
    }

    /// `pictures` one after another, each `took` long. Of the second half: how old the
    /// oldest was when the display took it, and the refreshes without a new one.
    fn run(
        display: &mut Display,
        beat: &mut Beat,
        pictures: u32,
        took: Duration,
    ) -> (Duration, u32) {
        let mut now = display.start + display.period / 3;
        let mut begun = vec![now];
        for _ in 0..pictures {
            // Asked again when it is time, as a window does.
            for _ in 0..2 {
                let shown = display.says(now);
                // A timer is late.
                now = beat.begin(now, Some(shown)).max(now) + MS / 4;
            }
            begun.push(now);
            now += took;
            beat.presented(display.present(now), took);
        }
        display.says(now + display.period * 3);
        let half = &display.taken[display.taken.len() / 2..];
        let age = |&(number, at): &(u32, u32)| display.time(at) - begun[number as usize];
        let oldest = half.iter().map(age).max().unwrap();
        let (first, last) = (half[0].1, half[half.len() - 1].1);
        (oldest, last - first + 1 - half.len() as u32)
    }

    /// Every refresh has a new picture, and none is older than what it takes to
    /// make it and a little: not a whole refresh old.
    #[test]
    fn a_picture_is_ready_just_before_the_display_takes_it() {
        for hz in [60.0, 143.9, 240.0] {
            let period = Duration::from_secs_f64(1.0 / hz);
            let mut display = Display::new(period, MS / 2);
            let mut beat = Beat::new(period);
            let took = MS;
            let (oldest, empty) = run(&mut display, &mut beat, 2000, took);
            assert!(empty <= 3, "{hz} Hz: {empty} refreshes without a picture");
            let most = took + LEAST + EARLIER + LATER;
            assert!(oldest <= most.max(period), "{hz} Hz: {oldest:?} old");
            assert!(
                hz > 100.0 || oldest < period / 3,
                "{hz} Hz: {oldest:?} of {period:?}"
            );
        }
    }

    /// A GPU that is slower than thought: pictures are begun earlier, until they
    /// are in time.
    #[test]
    fn a_slow_gpu_has_its_pictures_begun_earlier() {
        let period = Duration::from_secs_f64(1.0 / 60.0);
        let mut display = Display::new(period, 6 * MS);
        let mut beat = Beat::new(period);
        let before = beat.lead();
        let (_, empty) = run(&mut display, &mut beat, 1000, 2 * MS);
        assert!(beat.lead() > before + 3 * MS, "{:?}", beat.lead());
        assert!(
            beat.late() > 0 && empty <= 20,
            "{} late, {empty} empty",
            beat.late()
        );
    }

    /// The first picture after a rest is begun at once, and so is each where the
    /// system says nothing.
    #[test]
    fn nothing_waits_that_need_not() {
        let period = 7 * MS;
        let mut beat = Beat::new(period);
        let now = Instant::now() + Duration::from_secs(5);
        assert_eq!(beat.begin(now, None), now);
        assert!(!beat.knows());
        let old = Shown {
            presented: 3,
            shown: 3,
            shown_at: 70,
            refresh: 70,
            time: now - Duration::from_secs(2),
        };
        assert_eq!(beat.begin(now, Some(old)), now);
        // The one before is not taken yet: the next is for the refresh after it.
        let fresh = Shown { time: now, ..old };
        let first = beat.begin(now, Some(fresh));
        beat.presented(4, MS);
        let second = beat.begin(
            first + MS,
            Some(Shown {
                presented: 4,
                ..fresh
            }),
        );
        assert!(second >= first + period - 2 * MS, "{:?}", second - first);
        // Minimized: no more news.
        assert!(beat.knows());
        beat.begin(now + Duration::from_secs(1), Some(fresh));
        assert!(!beat.knows());
    }
}
