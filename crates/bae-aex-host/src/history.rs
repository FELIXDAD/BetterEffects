//! The last nonempty scene window per instance, shared by the graph,
//! transport and converted layer caches. Empty bounds requests keep it.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::ipc::{FrameContext, MOST_MOMENTS, Moment};

const INSTANCES: usize = 8;
const BYTES: usize = 128 << 20;

/// An LRU limited by both the number of instances and the total size of
/// their retained samples. A new stage revision invalidates every entry.
#[derive(Debug)]
pub struct Windows<K, V> {
    document: u64,
    entries: VecDeque<(K, V, usize)>,
}

impl<K, V> Default for Windows<K, V> {
    fn default() -> Self {
        Self {
            document: 0,
            entries: VecDeque::new(),
        }
    }
}

impl<K: Eq, V> Windows<K, V> {
    /// Begin a request for this document revision. Zero disables reuse.
    pub fn open(&mut self, document: u64) {
        if document != self.document || document == 0 {
            self.entries.clear();
            self.document = document;
        }
    }

    /// Borrow an instance's last window and mark it as recently used.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let i = self.entries.iter().position(|(k, ..)| k == key)?;
        let entry = self.entries.remove(i)?;
        self.entries.push_back(entry);
        Some(&self.entries.back()?.1)
    }

    /// Replace the window, evicting older entries to fit both budgets.
    /// A window larger than the entire byte budget is never retained.
    pub fn put(&mut self, key: K, value: V, bytes: usize) {
        self.entries.retain(|(k, ..)| *k != key);
        if self.document == 0 || bytes > BYTES {
            return;
        }
        let mut total = bytes + self.entries.iter().map(|(_, _, n)| n).sum::<usize>();
        while self.entries.len() >= INSTANCES || total > BYTES {
            total -= self.entries.pop_front().unwrap().2;
        }
        self.entries.push_back((key, value, bytes));
    }
}

impl Moment {
    /// Charge each snapshot once for its serialized payload and at least the
    /// size of the layer and mask structs. Shared allocations may be overcounted.
    pub fn measured(mut self) -> Arc<Self> {
        #[derive(Default)]
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0 = self.0.saturating_add(bytes.len());
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut n = Count::default();
        self.bytes = if serde_json::to_writer(&mut n, &self).is_ok() {
            n.0.max(
                std::mem::size_of_val(&self.layers[..]) + std::mem::size_of_val(&self.masks[..]),
            ) + std::mem::size_of::<Self>()
        } else {
            BYTES + 1
        };
        Arc::new(self)
    }
}

/// Memory charge for the IPC representation of a window.
pub fn weight(samples: &[Arc<Moment>]) -> usize {
    samples
        .iter()
        .fold(0usize, |n, m| n.saturating_add(m.bytes))
}

/// The transport's per-instance windows and the serial of its last send.
#[derive(Default)]
pub struct History {
    next: u64,
    windows: Windows<u64, (u64, Vec<Arc<Moment>>)>,
}

impl History {
    pub(crate) fn forget(&mut self) {
        self.windows.entries.clear();
    }

    /// The client uses allocation identity, never just time equality. A change
    /// in detail level, masks, scale or source therefore sends the data again.
    pub(crate) fn pack(&mut self, instance: u64, frame: &mut FrameContext) {
        let document = frame.animation.document;
        self.windows.open(document);
        if frame.moments.is_empty() || document == 0 {
            return;
        }
        let current = std::mem::take(&mut frame.moments);
        self.next = self.next.wrapping_add(1).max(1);
        let mut base = 0;
        if let Some((id, last)) = self.windows.get(&instance) {
            for m in &current {
                let i = last.partition_point(|old| old.time < m.time);
                if last.get(i).is_some_and(|old| Arc::ptr_eq(m, old)) {
                    base = *id;
                    frame.moment_order.push((i + 1) as u16);
                } else {
                    frame.moment_order.push(0);
                    frame.moments.push(m.clone());
                }
            }
        } else {
            frame.moments.clone_from(&current);
        }
        if base == 0 {
            frame.moment_order.clear();
        }
        frame.moment_window = Some([self.next, base]);
        let bytes = weight(&current);
        self.windows.put(instance, (self.next, current), bytes);
    }

    /// A message may have been packed without reaching the runner. Never
    /// resolve indices against another window. NeedsList requests a full resend.
    pub fn receive(&mut self, instance: u64, frame: &mut FrameContext) -> bool {
        self.windows.open(frame.animation.document);
        if frame.moment_order.len() > MOST_MOMENTS || frame.moments.len() > MOST_MOMENTS {
            return false;
        }
        let Some([id, base]) = frame.moment_window.take() else {
            return frame.moment_order.is_empty();
        };
        if !frame.moment_order.is_empty() {
            let Some((previous, last)) = self.windows.get(&instance) else {
                return false;
            };
            if *previous != base || base == 0 {
                return false;
            }
            let mut fresh = std::mem::take(&mut frame.moments).into_iter();
            for index in std::mem::take(&mut frame.moment_order) {
                let sample = match index {
                    0 => fresh.next(),
                    i => last.get(usize::from(i - 1)).cloned(),
                };
                let Some(sample) = sample else { return false };
                frame.moments.push(sample);
            }
            if fresh.next().is_some() {
                return false;
            }
        }
        self.windows.put(
            instance,
            (id, frame.moments.clone()),
            weight(&frame.moments),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::Animation;

    #[test]
    fn dropping_a_packed_window_requests_a_full_resend() {
        let (mut client, mut runner) = (History::default(), History::default());
        let sample = |time| {
            Moment {
                time,
                bytes: 0,
                layers: Vec::new(),
                masks: Vec::new(),
            }
            .measured()
        };
        let mut frame = FrameContext {
            animation: Animation {
                document: 1,
                ..Default::default()
            },
            moments: vec![sample(0.), sample(1.)],
            ..Default::default()
        };
        let mut first = frame.clone();
        client.pack(7, &mut first);
        assert!(runner.receive(7, &mut first));
        frame.moments.remove(0);
        frame.moments.push(sample(2.));
        let mut dropped = frame.clone();
        client.pack(7, &mut dropped);
        frame.moments.remove(0);
        frame.moments.push(sample(3.));
        let mut delta = frame.clone();
        client.pack(7, &mut delta);
        assert_eq!(delta.moment_window, Some([3, 2]));
        assert!(!runner.receive(7, &mut delta));
        client.forget();
        let mut full = frame.clone();
        client.pack(7, &mut full);
        assert_eq!(full.moment_window, Some([4, 0]));
        assert_eq!(full.moments.len(), 2);
        assert!(runner.receive(7, &mut full));
        assert_eq!(full, frame);
    }

    #[test]
    fn interleaved_instances_each_send_one_new_scene() {
        let (mut client, mut runner) = (History::default(), History::default());
        let sample = |i| {
            Moment {
                time: f64::from(i),
                bytes: 0,
                layers: Vec::new(),
                masks: Vec::new(),
            }
            .measured()
        };
        let mut frames = [0, 1, 2].map(|_| FrameContext {
            animation: Animation {
                document: 1,
                ..Default::default()
            },
            moments: (0..200).map(sample).collect(),
            ..Default::default()
        });
        for i in 0..60 {
            for (id, frame) in frames.iter_mut().enumerate() {
                let mut wire = frame.clone();
                client.pack(id as u64, &mut wire);
                assert_eq!(wire.moments.len(), if i == 0 { 200 } else { 1 });
                assert!(runner.receive(id as u64, &mut wire));
                assert_eq!(&wire, frame);
                frame.moments.remove(0);
                frame.moments.push(sample(200 + i));
            }
        }
    }

    #[test]
    fn windows_drop_the_least_recent_instance_and_respect_the_byte_cap() {
        let mut windows = Windows::default();
        windows.open(1);
        for i in 0..INSTANCES {
            windows.put(i, i, 1);
        }
        assert_eq!(windows.get(&0), Some(&0));
        windows.put(INSTANCES, 11, 1);
        assert_eq!(windows.get(&1), None);
        assert_eq!(windows.get(&0), Some(&0));
        windows.put(10, 10, BYTES);
        assert_eq!(windows.get(&0), None);
        windows.put(11, 11, BYTES + 1);
        assert_eq!(windows.get(&11), None);
        assert_eq!(windows.get(&10), Some(&10));
        windows.open(2);
        assert_eq!(windows.get(&10), None);
    }

    #[test]
    fn only_the_new_scene_crosses_the_pipe_for_a_sliding_window() {
        let (mut client, mut runner) = (History::default(), History::default());
        let sample = |i| {
            Arc::new(Moment {
                time: f64::from(i) / 25.0,
                bytes: 128,
                layers: Vec::new(),
                masks: Vec::new(),
            })
        };
        let mut frame = FrameContext {
            animation: Animation {
                document: 1,
                ..Default::default()
            },
            moments: (0..200).map(sample).collect(),
            ..Default::default()
        };
        let mut send = |frame: &FrameContext, expected| {
            let mut wire = frame.clone();
            client.pack(1, &mut wire);
            assert_eq!(wire.moments.len(), expected);
            let bytes = serde_json::to_vec(&wire).unwrap();
            let mut received: FrameContext = serde_json::from_slice(&bytes).unwrap();
            if expected == 1 {
                assert!(!History::default().receive(1, &mut received.clone()));
            }
            assert!(runner.receive(1, &mut received));
            assert_eq!(received.moments.len(), frame.moments.len());
            for (a, b) in received.moments.iter().zip(&frame.moments) {
                assert!((a.time - b.time).abs() < 1e-8);
            }
        };
        send(&frame, 200);
        send(
            &FrameContext {
                animation: frame.animation.clone(),
                ..Default::default()
            },
            0,
        );
        frame.moments.remove(0);
        frame.moments.push(sample(200));
        send(&frame, 1);
        frame.moments[0] = sample(1);
        send(&frame, 1);
        frame.animation.document += 1;
        send(&frame, 200);
        frame.animation.document = 0;
        send(&frame, 200);
        send(&frame, 200);
    }
}
