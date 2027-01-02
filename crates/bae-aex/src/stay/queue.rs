//! One subscription per resident. Queue workers never wait for the plug-in.
//! Only the frame being reported is available for a thumbnail request.

use std::collections::VecDeque;
use std::sync::{Arc, Weak};

use bae_aex_host::ipc::Runner;
use bae_aex_host::service::{Op, UNAVAILABLE};
pub use bae_aex_host::stay::queue::{Item, Update};
use bae_ipc::shm::Shm;
use bae_media::small::Small;
use parking_lot::Mutex;
use serde_json::Value;

struct Event(Update, Option<Small>);

#[derive(Default)]
struct Inbox {
    enabled: bool,
    pending: VecDeque<Arc<Event>>,
}

struct Reader {
    inbox: Mutex<Inbox>,
    wake: Box<dyn Fn() + Send + Sync>,
}

static READERS: Mutex<Vec<Weak<Reader>>> = Mutex::new(Vec::new());

/// Install before calling the plug-in's entry point. The wake-up only
/// signals that there is data. Multiple wakes can safely coalesce.
pub fn attach(runner: &mut Runner, wake: impl Fn() + Send + Sync + 'static) {
    let reader = Arc::new(Reader {
        inbox: Mutex::default(),
        wake: Box::new(wake),
    });
    let mut current: Option<Arc<Event>> = None;
    runner.set_service("io", move |call, _| {
        if call.path != "io/queue" {
            return Err(UNAVAILABLE);
        }
        let value = match call.op {
            Op::Subscribe => {
                let enabled = call.data.as_bool().ok_or(UNAVAILABLE)?;
                let mut readers = READERS.lock();
                let mut inbox = reader.inbox.lock();
                readers.retain(|r| r.strong_count() > 0 && r.as_ptr() != Arc::as_ptr(&reader));
                if enabled {
                    readers.push(Arc::downgrade(&reader));
                }
                inbox.enabled = enabled;
                inbox.pending.clear();
                current = None;
                Value::Null
            }
            Op::Read => {
                current = reader.inbox.lock().pending.pop_front();
                match &current {
                    Some(event) => serde_json::to_value(&event.0).map_err(|_| UNAVAILABLE)?,
                    None => Value::Null,
                }
            }
            Op::Frame => {
                let [w, h]: [u32; 2] =
                    serde_json::from_value(call.data).map_err(|_| UNAVAILABLE)?;
                let picture = current
                    .as_ref()
                    .and_then(|e| e.1.as_ref())
                    .ok_or(UNAVAILABLE)?;
                if w == 0 || h == 0 {
                    return Err(UNAVAILABLE);
                }
                let thumb = picture.inside([w, h]);
                let bytes = thumb.packed().ok_or(UNAVAILABLE)?;
                let mut block = Shm::create(bytes.len()).map_err(|_| UNAVAILABLE)?;
                block.map.copy_from_slice(&bytes);
                return Ok((thumb.size.into(), Some(block)));
            }
            _ => return Err(UNAVAILABLE),
        };
        Ok((value, None))
    });
}

/// Readers present when this batch began. A late subscriber cannot receive
/// an item from a session whose opening event it missed.
#[derive(Clone, Debug)]
pub struct Batch(Vec<Weak<Reader>>);

impl Batch {
    /// Capture the active observers before copying settings or pixels.
    pub fn subscribers() -> Option<Self> {
        let mut readers = READERS.lock();
        readers.retain(|r| {
            r.upgrade()
                .is_some_and(|reader| reader.inbox.lock().enabled)
        });
        (!readers.is_empty()).then(|| Self(readers.clone()))
    }

    /// Publish an event to this batch's observers. Bound the backlog of
    /// pictures even if an observer hangs on the first frame.
    pub fn publish(&self, update: Update, picture: Option<Small>) {
        let event = Arc::new(Event(update, picture));
        for reader in self.0.iter().filter_map(Weak::upgrade) {
            let mut inbox = reader.inbox.lock();
            if !inbox.enabled {
                continue;
            }
            if inbox.pending.len() >= 32 {
                if let Some(pos) = inbox
                    .pending
                    .iter()
                    .position(|v| matches!(v.0, Update::Frame(..)))
                {
                    inbox.pending.remove(pos);
                } else if matches!(event.0, Update::Frame(..)) {
                    continue;
                } else if inbox.pending.len() >= 1024 {
                    inbox.pending.clear();
                    inbox.enabled = false;
                    continue;
                }
            }
            let wake = inbox.pending.is_empty();
            inbox.pending.push_back(event.clone());
            drop(inbox);
            if wake {
                (reader.wake)();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn slow_queue_reader_keeps_boundaries_and_last_picture() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let flag = wakes.clone();
        let reader = Arc::new(Reader {
            inbox: Mutex::new(Inbox {
                enabled: true,
                ..Inbox::default()
            }),
            wake: Box::new(move || {
                flag.fetch_add(1, Ordering::Relaxed);
            }),
        });
        let batch = Batch(vec![Arc::downgrade(&reader)]);
        batch.publish(Update::Begin("Live.bae".into(), vec![]), None);
        batch.publish(Update::Item(9), None);
        for n in 0..100 {
            batch.publish(
                Update::Frame(0, Some(n), 1, 1),
                Some(Small {
                    size: [1, 1],
                    rgba: vec![n as u8, 0, 0, 255],
                }),
            );
        }
        batch.publish(Update::Warning(0, "missing".into()), None);
        batch.publish(Update::Done, None);
        batch.publish(Update::Finish, None);
        let mut inbox = reader.inbox.lock();
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        assert_eq!(inbox.pending.len(), 32);
        assert!(matches!(inbox.pending[0].0, Update::Begin(..)));
        assert!(matches!(inbox.pending[1].0, Update::Item(9)));
        assert!(matches!(
            inbox.pending[28].0,
            Update::Frame(0, Some(99), 1, 1)
        ));
        assert_eq!(inbox.pending[28].1.as_ref().unwrap().rgba[0], 99);
        assert!(matches!(inbox.pending[29].0, Update::Warning(0, _)));
        assert!(matches!(inbox.pending[30].0, Update::Done));
        assert!(matches!(inbox.pending[31].0, Update::Finish));
        inbox.pending.clear();
        inbox.enabled = false;
        drop(inbox);
        batch.publish(Update::Stopped, None);
        assert!(reader.inbox.lock().pending.is_empty());
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
    }
}
