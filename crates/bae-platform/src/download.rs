//! Choosing between byte-identical copies. Time and file length come from the caller.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const CONNECT: &str = "3";
const WINDOW: Duration = Duration::from_secs(5);
const SLOW: u64 = 500_000;
const COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub bytes: u64,
    pub per_second: u64,
    pub switched: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    Switch,
    Stalled,
}

/// The first slow window buys one comparison, including the return trip if necessary.
/// Later a drop must be both absolute and relative to this server's own previous speed.
#[derive(Default)]
pub struct Meter {
    samples: VecDeque<(Instant, u64)>,
    changed: Option<Instant>,
    probe: Option<u64>,
    settled: Option<Instant>,
    baseline: u64,
    pub progress: Progress,
}

impl Meter {
    /// A pause or a new curl process starts a fresh window, never counting the existing prefix.
    pub fn start(&mut self, now: Instant, bytes: u64) {
        self.samples.clear();
        self.samples.push_back((now, bytes));
        self.changed = Some(now);
        self.progress.bytes = bytes;
        self.progress.per_second = 0;
    }

    pub fn sample(&mut self, now: Instant, bytes: u64, multiple: bool, another: bool) -> Action {
        if self.progress.bytes != bytes {
            self.changed = Some(now);
        }
        self.samples.push_back((now, bytes));
        while self.samples.get(1).is_some_and(|s| now - s.0 >= WINDOW) {
            self.samples.pop_front();
        }
        let (then, prefix) = self.samples[0];
        let elapsed = now - then;
        let rate =
            bytes.saturating_sub(prefix).saturating_mul(1000) / (elapsed.as_millis() as u64).max(1);
        self.progress.bytes = bytes;
        self.progress.per_second = rate;
        if multiple && self.changed.is_some_and(|last| now - last >= WINDOW) {
            return Action::Stalled;
        }
        if !another || elapsed < WINDOW {
            return Action::Continue;
        }
        if let Some(first) = self.probe.take() {
            self.settled = Some(now);
            self.baseline = first.max(rate);
            if rate >= first {
                return Action::Continue;
            }
        } else if rate < SLOW
            && self.settled.is_none_or(|since| {
                now - since >= COOLDOWN && rate.saturating_mul(2) < self.baseline
            })
        {
            self.probe = Some(rate);
        } else {
            return Action::Continue;
        }
        Action::Switch
    }
}

// One preference for the lifetime of the program. Never persist URLs or query strings.
static PREFERRED: Mutex<String> = Mutex::new(String::new());

fn host(url: &str) -> &str {
    let host = url.split_once("://").map_or(url, |(_, tail)| tail);
    match host.split('/').next().unwrap_or_default() {
        "raw.githubusercontent.com" => "github.com",
        other => other,
    }
}

pub fn preferred(url: &str) -> bool {
    host(url) == *PREFERRED.lock().unwrap()
}

/// Indices into the caller's URLs. An author's own package may have a third copy.
pub struct Route {
    order: Vec<usize>,
    empty: Vec<u8>,
    furthest: u64,
    pub patient: bool,
    pub multiple: bool,
    pub meter: Meter,
}

impl Route {
    pub fn new(urls: &[String]) -> Self {
        let mut order: Vec<_> = (0..urls.len()).collect();
        if let Some(i) = urls.iter().position(|u| preferred(u)) {
            order[..=i].rotate_right(1);
        }
        Self {
            order,
            empty: vec![0; urls.len()],
            furthest: 0,
            patient: urls.len() < 2,
            multiple: urls.len() > 1,
            meter: Meter::default(),
        }
    }

    pub fn current(&self) -> usize {
        self.order[0]
    }

    pub fn start(&mut self, now: Instant, bytes: u64) {
        self.furthest = self.furthest.max(bytes);
        self.meter.start(now, bytes);
    }

    pub fn sample(&mut self, now: Instant, bytes: u64) -> Action {
        self.meter.sample(
            now,
            bytes,
            !self.patient,
            !self.patient && self.order.len() > 1,
        )
    }

    pub fn switch(&mut self) {
        self.order.swap(0, 1);
        self.meter.progress.switched = true;
    }

    /// None means wrong or missing content. A broken connection can keep taking
    /// turns as long as it adds new bytes, even if a server refuses Range.
    pub fn failed(&mut self, length: Option<u64>) -> bool {
        if !self.multiple {
            return false;
        }
        let i = self.order.remove(0);
        let empty = &mut self.empty[i];
        match length {
            None => *empty = u8::MAX,
            Some(n) if n > self.furthest => {
                self.furthest = n;
                *empty = 0;
            }
            Some(_) => *empty += 1,
        }
        if *empty < if self.patient { 1 } else { 2 } {
            self.order.push(i);
        }
        // One last patient round for unreachable servers. Never resurrect bad content.
        if self.order.is_empty() && !self.patient {
            self.order
                .extend((0..self.empty.len()).filter(|&j| self.empty[j] == 2));
            if !self.order.is_empty() {
                self.patient = true;
            }
        }
        self.meter.probe = None;
        self.meter.progress.switched |= self.order.first().is_some_and(|next| *next != i);
        !self.order.is_empty()
    }

    /// Only a verified download earns a preference.
    pub fn verified(&self, url: &str) {
        if self.meter.progress.switched {
            *PREFERRED.lock().unwrap() = host(url).to_owned();
        }
    }
}

/// On Windows a directory entry can still have the length from before curl opened the file.
pub fn size(path: &std::path::Path) -> u64 {
    #[cfg(windows)]
    let metadata = std::fs::File::open(path).and_then(|f| f.metadata());
    #[cfg(not(windows))]
    let metadata = std::fs::metadata(path);
    metadata.map_or(0, |m| m.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{Continue, Stalled, Switch};

    #[test]
    fn slowdowns_are_compared_again_and_stalls_skip_the_cooldown() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut meter = Meter::default();
        meter.start(start, 0);
        // An initially fast server slows. Its last five seconds count, not the whole transfer.
        assert_eq!(meter.sample(at(5), 5_000_000, true, true), Continue);
        assert_eq!(meter.sample(at(10), 7_000_000, true, true), Switch);
        meter.start(at(10), 7_000_000);
        assert_eq!(meter.sample(at(15), 7_500_000, true, true), Switch);
        meter.start(at(15), 7_500_000);
        // Neither the cooldown nor the half-speed boundary allows a comparison.
        for t in (20..=40).step_by(5) {
            assert_eq!(
                meter.sample(at(t), 7_500_000 + (t - 15) * 150_000, true, true),
                Continue
            );
        }
        assert_eq!(meter.sample(at(45), 12_250_000, true, true), Continue);
        assert_eq!(meter.sample(at(50), 13_000_000, true, true), Switch);
        meter.start(at(50), 13_000_000);
        assert_eq!(meter.sample(at(55), 13_500_000, true, true), Switch);
        meter.start(at(55), 13_500_000);
        assert_eq!(meter.sample(at(60), 15_500_000, true, true), Continue);
        assert_eq!(meter.sample(at(65), 15_500_000, true, true), Stalled);
        assert_eq!(meter.sample(at(66), 15_500_000, false, false), Continue);
    }

    #[test]
    fn only_unreachable_copies_get_the_last_round() {
        let mut route = Route::new(&["a".into(), "b".into()]);
        assert!(route.failed(None));
        assert!(route.failed(Some(0)));
        assert!(route.failed(Some(0)));
        assert!(route.patient);
        assert_eq!(route.current(), 1);
        assert!(!route.failed(Some(0)));
    }

    #[test]
    fn replaying_the_same_prefix_does_not_buy_infinite_retries() {
        let mut route = Route::new(&["a".into(), "b".into()]);
        for i in 0..7 {
            route.start(Instant::now(), 0);
            assert_eq!(route.failed(Some(100)), i < 6);
        }
        assert!(route.patient);
    }
}
