//! Disk preview spans for a single scene and display resolution.
use bae_model::{FrameRate, Time, TimeRange};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

#[derive(Debug)]
pub(crate) struct Marks {
    spans: Mutex<BTreeMap<Time, Time>>,
    rate: FrameRate,
    repaint: egui::Context,
}

impl Marks {
    pub fn new(rate: FrameRate, repaint: &egui::Context) -> Arc<Self> {
        Arc::new(Self {
            spans: Mutex::default(),
            rate,
            repaint: repaint.clone(),
        })
    }

    pub fn visit(&self, mut draw: impl FnMut(TimeRange)) {
        for (&start, &end) in self.spans.lock().unwrap().iter() {
            draw(TimeRange::new(start, end));
        }
    }

    pub fn contains(&self, time: Time) -> bool {
        self.spans
            .lock()
            .unwrap()
            .range(..=time)
            .next_back()
            .is_some_and(|(_, &end)| time < end)
    }

    pub fn frame(self: &Arc<Self>, at: Time) -> Mark {
        Mark {
            marks: Arc::downgrade(self),
            at,
        }
    }

    fn set(&self, time: Time, present: bool) {
        let end = self.rate.frame_to_time(self.rate.time_to_frame(time) + 1);
        let mut spans = self.spans.lock().unwrap();
        let prev = spans.range(..=time).next_back().map(|(&a, &b)| (a, b));
        if let Some((a, b)) = prev.filter(|&(_, b)| b > time) {
            if present {
                return;
            }
            spans.remove(&a);
            if a < time {
                spans.insert(a, time);
            }
            if b > end {
                spans.insert(end, b);
            }
        } else if present {
            let start = prev.filter(|&(_, b)| b == time).map_or(time, |(a, _)| a);
            let stop = spans.remove(&end).unwrap_or(end);
            spans.insert(start, stop);
        } else {
            return;
        }
        drop(spans);
        self.repaint.request_repaint();
    }
}

/// A queued save is not yet a cached frame. Only the disk index can confirm it.
pub(crate) struct Mark {
    marks: Weak<Marks>,
    at: Time,
}

impl Mark {
    pub fn confirm(self, shown: &mut Vec<Receipt>) {
        let Some(marks) = self.marks.upgrade() else {
            return;
        };
        shown.retain(|r| r.0.marks.strong_count() > 0);
        if !shown.iter().any(|r| r.0.marks.ptr_eq(&self.marks)) {
            marks.set(self.at, true);
            shown.push(Receipt(self));
        }
    }
}

/// Eviction, clearing the cache, or a failed read withdraws the mark.
pub(crate) struct Receipt(Mark);

impl Drop for Receipt {
    fn drop(&mut self) {
        if let Some(marks) = self.0.marks.upgrade() {
            marks.set(self.0.at, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_confirmed_disk_frames_join_the_bar_and_evictions_split_it() {
        let rate = FrameRate::FPS_29_97;
        let t = |f| rate.frame_to_time(f);
        let marks = Marks::new(rate, &egui::Context::default());
        let shown = || {
            let mut list = Vec::new();
            marks.visit(|span| list.push((span.start, span.end)));
            list
        };
        let mut files = [vec![], vec![], vec![]];
        let pending = marks.frame(t(1));
        assert!(shown().is_empty());
        marks.frame(t(2)).confirm(&mut files[2]);
        marks.frame(t(0)).confirm(&mut files[0]);
        pending.confirm(&mut files[1]);
        assert_eq!(shown(), [(t(0), t(3))]);
        assert!(marks.contains(t(1)));
        assert!(!marks.contains(t(3)));
        files[1].clear();
        assert!(!marks.contains(t(1)));
        assert_eq!(shown(), [(t(0), t(1)), (t(2), t(3))]);
        drop(files);
        assert!(shown().is_empty());
    }
}
