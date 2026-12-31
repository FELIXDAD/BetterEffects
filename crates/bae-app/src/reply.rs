//! One result from a worker, polled by the UI. A full multi-message channel
//! would compile its queues and blocking waits for each result type.

use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;

use parking_lot::Mutex;

/// Returns the worker's callback and the UI's end. Call the callback before
/// waking the UI. Dropping either end discards its interest in the result.
pub fn reply<T>() -> (impl FnOnce(T), Reply<T>) {
    let slot = Arc::new(Mutex::new(None));
    let receiver = Reply(slot.clone());
    (move |value| *slot.lock() = Some(value), receiver)
}

/// The UI's end of [`reply`].
pub struct Reply<T>(Arc<Mutex<Option<T>>>);

impl<T> Reply<T> {
    /// Take the result once, without waiting even if the worker is writing it.
    pub fn try_recv(&self) -> Result<T, TryRecvError> {
        let Some(mut slot) = self.0.try_lock() else {
            return Err(TryRecvError::Empty);
        };
        // Only the callback has another reference. While we hold the lock
        // it cannot write a result between checking the slot and the count.
        match slot.take() {
            Some(value) => Ok(value),
            None if Arc::strong_count(&self.0) == 1 => Err(TryRecvError::Disconnected),
            None => Err(TryRecvError::Empty),
        }
    }
}

impl<T> fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reply { .. }")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_result_or_a_closed_worker() {
        let (send, receive) = reply();
        assert_eq!(receive.try_recv(), Err(TryRecvError::Empty));
        std::thread::spawn(move || send(42)).join().unwrap();
        assert_eq!(receive.try_recv(), Ok(42));
        assert_eq!(receive.try_recv(), Err(TryRecvError::Disconnected));

        let (send, receive) = reply::<()>();
        drop(send);
        assert_eq!(receive.try_recv(), Err(TryRecvError::Disconnected));
    }

    #[test]
    fn polling_never_waits_and_cancelling_releases_the_result() {
        let (send, receive) = reply();
        let held = receive.0.lock();
        assert_eq!(receive.try_recv(), Err(TryRecvError::Empty));
        drop(held);
        let value = Arc::new(1);
        drop(receive);
        send(value.clone());
        assert_eq!(Arc::strong_count(&value), 1);
    }
}
