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
        } else if let Some(since) = self.settled {
            if self.baseline == 0 {
                self.baseline = rate;
            }
            if now - since < COOLDOWN || rate >= SLOW || rate.saturating_mul(2) >= self.baseline {
                return Action::Continue;
            }
            self.settled = Some(now);
            self.baseline = 0;
        } else if rate < SLOW {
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
            multiple: urls.len() > 1,
            meter: Meter::default(),
        }
    }

    pub fn current(&self) -> usize {
        self.order[0]
    }

    pub fn sample(&mut self, now: Instant, bytes: u64) -> Action {
        self.meter
            .sample(now, bytes, self.multiple, self.order.len() > 1)
    }

    pub fn switch(&mut self) {
        self.order.swap(0, 1);
        self.meter.progress.switched = true;
    }

    /// Retire a failed copy. A Windows certificate lookup that timed out may get one
    /// more turn with the compatibility option, after all the other copies.
    pub fn failed(&mut self, retry_last: bool) -> bool {
        let failed = self.order.remove(0);
        if retry_last {
            self.order.push(failed);
        }
        self.meter.probe = None;
        self.meter.progress.switched = true;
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
