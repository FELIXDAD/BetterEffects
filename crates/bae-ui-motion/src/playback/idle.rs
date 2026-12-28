//! Frames prepared by the Composition viewer while it is idle.
use crate::session::PreviewRange;
use bae_model::{FrameRate, Time, TimeRange};
use std::time::{Duration, Instant};

/// The viewer hears of frames cached meanwhile (the green line grows) so often, not for
/// each one: drawing the window cost more than many a frame (#2658).
pub(super) const TOLD: Duration = Duration::from_millis(100);

/// So many frames at most from one pass of the viewer to the next.
const MOST: usize = 64;

/// How many frames may be drawn until the viewer has its next pass, after one that let
/// `batch` be drawn; `all` of those were. A viewer that is not shown any more asks for no
/// more, so that heavy ones are few; of light ones there have to be enough for the time.
pub(super) fn batch(batch: usize, all: bool, in_front: bool) -> usize {
    match in_front {
        true if all => (batch * 2).clamp(super::DEPTH, MOST),
        true => batch.max(super::DEPTH),
        false => super::DEPTH,
    }
}

/// While the user works in another program, that one has the graphics card most of the
/// time: one frame is drawn at a time, and after it nothing for twice as long as it took.
/// (AE goes on as if it was in front.)
#[derive(Debug, Default)]
pub(super) struct Rest {
    began: Option<Instant>,
    until: Option<Instant>,
}

impl Rest {
    const LONGEST: Duration = Duration::from_secs(2);

    /// A frame is begun.
    pub(super) fn begun(&mut self, now: Instant) {
        self.began = Some(now);
    }

    /// It is done.
    pub(super) fn done(&mut self, now: Instant) {
        if let Some(began) = self.began.take() {
            let took = now.saturating_duration_since(began);
            self.until = Some(now + (took * 2).min(Self::LONGEST));
        }
    }

    /// How long there is nothing to do yet.
    pub(super) fn left(&self, now: Instant) -> Option<Duration> {
        let left = self.until?.saturating_duration_since(now);
        (!left.is_zero()).then_some(left)
    }

    /// The user is back; whether that ends a rest.
    pub(super) fn over(&mut self) -> bool {
        self.began = None;
        self.until.take().is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    FromStart,
    FromCurrent,
    AroundCurrent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    first: i64,
    last: i64,
    current: i64,
    order: Order,
}

impl Plan {
    pub(crate) fn from_prefs(
        prefs: &bae_prefs::Preferences,
        info: &bae_motion::query::CompInfo,
        time: Time,
    ) -> Option<Self> {
        let range = match prefs.str("previews.cache_range") {
            "entire_duration" => PreviewRange::EntireDuration,
            "work_area" => PreviewRange::WorkArea,
            _ => PreviewRange::WorkAreaExtended,
        }
        .bounds(info, time);
        let order = match prefs.str("previews.cache_frames_order") {
            "from_start_of_range" => Order::FromStart,
            "from_current_time" => Order::FromCurrent,
            _ => Order::AroundCurrent,
        };
        Self::new(range, time, info.frame_rate, order)
    }

    fn new(range: TimeRange, time: Time, rate: FrameRate, order: Order) -> Option<Self> {
        if range.start >= range.end {
            return None;
        }
        let first = rate.time_to_frame(range.start);
        let first = first + i64::from(rate.frame_to_time(first) < range.start);
        let last = rate.time_to_frame(range.end - Time(1));
        if first > last {
            return None;
        }
        Some(Self {
            first,
            last,
            current: rate.time_to_frame(time).clamp(first, last),
            order,
        })
    }

    /// One frame by ordinal, so long compositions never allocate a list of times.
    pub(super) fn frame(self, n: i64) -> Option<i64> {
        let count = self.last - self.first + 1;
        if n >= count {
            return None;
        }
        Some(match self.order {
            Order::FromStart => self.first + n,
            Order::FromCurrent => self.first + (self.current - self.first + n) % count,
            Order::AroundCurrent => {
                let left = self.current - self.first;
                let right = self.last - self.current;
                let pairs = left.min(right);
                if n <= pairs * 2 {
                    if n % 2 == 1 {
                        self.current + (n + 1) / 2
                    } else {
                        self.current - n / 2
                    }
                } else if right > left {
                    self.current + n - pairs
                } else {
                    self.current - n + pairs
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_grows_while_all_of_it_is_drawn() {
        let mut n = super::super::DEPTH;
        for _ in 0..10 {
            n = batch(n, true, true);
        }
        assert_eq!(n, MOST);
        assert_eq!(batch(n, false, true), MOST);
        // Heavy frames: not all were drawn, no more are asked for.
        assert_eq!(batch(3, false, true), 3);
        assert_eq!(batch(n, true, false), super::super::DEPTH);
    }

    #[test]
    fn behind_another_program_two_thirds_of_the_time_are_free() {
        let (mut rest, mut now) = (Rest::default(), Instant::now());
        assert_eq!(rest.left(now), None);
        let ms = Duration::from_millis;
        rest.begun(now);
        now += ms(30);
        rest.done(now);
        assert_eq!(rest.left(now), Some(ms(60)));
        assert_eq!(rest.left(now + ms(60)), None);
        // Not for ever after a heavy one.
        rest.begun(now);
        now += Duration::from_secs(20);
        rest.done(now);
        assert_eq!(rest.left(now), Some(Rest::LONGEST));
        assert!(rest.over());
        assert_eq!(rest.left(now), None);
        assert!(!rest.over());
    }

    #[test]
    fn ordering_visits_every_frame_once_within_the_half_open_range() {
        let plan = Plan {
            first: 2,
            current: 4,
            last: 7,
            order: Order::AroundCurrent,
        };
        let frames = |p: Plan| (0..).map_while(|n| p.frame(n)).collect::<Vec<_>>();
        assert_eq!(frames(plan), [4, 5, 3, 6, 2, 7]);
        assert_eq!(
            frames(Plan {
                order: Order::FromCurrent,
                ..plan
            }),
            [4, 5, 6, 7, 2, 3]
        );
        assert_eq!(
            frames(Plan {
                order: Order::FromStart,
                ..plan
            }),
            [2, 3, 4, 5, 6, 7]
        );
        assert_eq!(frames(Plan { current: 7, ..plan }), [7, 6, 5, 4, 3, 2]);
    }
}
