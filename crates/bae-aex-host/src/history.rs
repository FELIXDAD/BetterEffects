//! A runner and its client keep the last nonempty window of scene snapshots.
//! A bounds request without any samples must not evict the render's window.

use std::sync::Arc;

use crate::ipc::{FrameContext, MOST_MOMENTS, Moment};

#[derive(Default)]
pub struct History {
    document: u64,
    last: Vec<Arc<Moment>>,
}

impl History {
    fn open(&mut self, document: u64) {
        if document != self.document || document == 0 {
            self.last.clear();
            self.document = document;
        }
    }

    /// The client uses allocation identity, never just time equality. A change
    /// in detail level, masks, scale or source therefore sends the data again.
    pub(crate) fn pack(&mut self, frame: &mut FrameContext) {
        self.open(frame.animation.document);
        if frame.moments.is_empty() || self.document == 0 {
            return;
        }
        let current = std::mem::take(&mut frame.moments);
        if self.last.is_empty() {
            frame.moments.clone_from(&current);
        } else {
            for m in &current {
                let i = self.last.partition_point(|old| old.time < m.time);
                if self.last.get(i).is_some_and(|old| Arc::ptr_eq(m, old)) {
                    frame.moment_order.push((i + 1) as u16);
                } else {
                    frame.moment_order.push(0);
                    frame.moments.push(m.clone());
                }
            }
        }
        self.last = current;
    }

    /// Restore the full ordered window before the host sees the command.
    /// A missing reference asks for one full resend via NeedsList.
    pub fn receive(&mut self, frame: &mut FrameContext) -> bool {
        self.open(frame.animation.document);
        if frame.moment_order.len() > MOST_MOMENTS || frame.moments.len() > MOST_MOMENTS {
            return false;
        }
        if !frame.moment_order.is_empty() {
            let mut fresh = std::mem::take(&mut frame.moments).into_iter();
            for index in std::mem::take(&mut frame.moment_order) {
                let sample = match index {
                    0 => fresh.next(),
                    i => self.last.get(usize::from(i - 1)).cloned(),
                };
                let Some(sample) = sample else { return false };
                frame.moments.push(sample);
            }
            if fresh.next().is_some() {
                return false;
            }
        }
        if self.document != 0 && !frame.moments.is_empty() {
            self.last.clone_from(&frame.moments);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::Animation;

    #[test]
    fn only_the_new_scene_crosses_the_pipe_for_a_sliding_window() {
        let (mut client, mut runner) = (History::default(), History::default());
        let sample = |i| {
            Arc::new(Moment {
                time: f64::from(i) / 25.0,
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
            client.pack(&mut wire);
            assert_eq!(wire.moments.len(), expected);
            let bytes = serde_json::to_vec(&wire).unwrap();
            let mut received: FrameContext = serde_json::from_slice(&bytes).unwrap();
            if expected == 1 {
                assert!(!History::default().receive(&mut received.clone()));
            }
            assert!(runner.receive(&mut received));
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
