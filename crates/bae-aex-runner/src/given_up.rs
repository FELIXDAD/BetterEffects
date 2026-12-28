//! Whether anybody still wants the frame a plug-in draws: many ask between two of their steps
//! (PF_ABORT, PF_PROGRESS), as After Effects lets go of a frame when the user goes on.
//!
//! BAE says it with a message ([`Request::GiveUp`]) nobody reads while the plug-in works: it
//! is looked for where it waits. A question of the plug-in's to BAE may come upon it.

use std::fs::File;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use bae_aex_host::ipc::Request;

/// Where BAE's messages come.
static INPUT: OnceLock<File> = OnceLock::new();
/// A frame is drawn.
static DRAWS: AtomicBool = AtomicBool::new(false);
/// Nobody wants it.
static GIVEN_UP: AtomicBool = AtomicBool::new(false);

/// BAE's messages come through `input`.
pub fn listens_to(input: File) {
    let _ = INPUT.set(input);
}

/// Runs `draw`, which a plug-in may be told to stop.
pub fn drawing<T>(draw: impl FnOnce() -> T) -> T {
    GIVEN_UP.store(false, Relaxed);
    DRAWS.store(true, Relaxed);
    let drawn = draw();
    DRAWS.store(false, Relaxed);
    drawn
}

/// The message was read, by who waited for another.
pub(crate) fn told() {
    GIVEN_UP.store(true, Relaxed);
}

/// Whether nobody wants the frame.
pub(crate) fn is() -> bool {
    if !DRAWS.load(Relaxed) {
        return false;
    }
    if GIVEN_UP.load(Relaxed) {
        return true;
    }
    // (Some ask for every line of the picture, on all threads.)
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    static LOOKED: AtomicU64 = AtomicU64::new(0);
    let now = BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64;
    if LOOKED.swap(now, Relaxed) == now {
        return false;
    }
    static MESSAGE: OnceLock<Vec<u8>> = OnceLock::new();
    let message = MESSAGE.get_or_init(|| {
        let mut bytes = Vec::new();
        bae_ipc::write_message(&mut bytes, &Request::GiveUp).expect("into memory");
        bytes
    });
    let came = INPUT
        .get()
        .is_some_and(|input| bae_ipc::comes_next(input, message));
    if came {
        told();
    }
    came
}
