//! A render can be interrupted by its host. The plug-in's own render thread
//! polls shared memory directly. A worker thread borrows the signal under a
//! lock so even a late poll cannot outlive the mapping.

use std::cell::Cell;
use std::sync::atomic::{AtomicPtr, AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};

thread_local! {
    static LOCAL: Cell<*const AtomicU8> = const { Cell::new(std::ptr::null()) };
}
static SHARED: AtomicPtr<AtomicU8> = AtomicPtr::new(std::ptr::null_mut());
// An export has no cancellation byte. Its workers must not fall through
// to the enclosing command's progress window.
static EXPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WORKERS: Mutex<()> = Mutex::new(());

/// Make the last byte of a frame mapping visible only while it is in use.
/// A runner handles one request at a time.
pub fn during<T>(signal: Option<&mut u8>, render: impl FnOnce() -> T) -> T {
    let Some(signal) = signal else {
        struct Export;
        impl Drop for Export {
            fn drop(&mut self) {
                EXPORT.store(false, Ordering::Release);
            }
        }
        EXPORT.store(true, Ordering::Release);
        let _export = Export;
        return render();
    };
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            LOCAL.set(std::ptr::null());
            let _guard = WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
            SHARED.store(std::ptr::null_mut(), Ordering::Release);
        }
    }
    let pointer = std::ptr::from_mut(signal).cast::<AtomicU8>();
    SHARED.store(pointer, Ordering::Release);
    LOCAL.set(pointer);
    let _reset = Reset;
    render()
}

pub(crate) fn abort() -> i32 {
    let local = LOCAL.get();
    let stopped = if !local.is_null() {
        // SAFETY: this thread is inside during(). The byte is dedicated to
        // atomic access by both processes. AtomicU8 has alignment one.
        unsafe { (*local).load(Ordering::Relaxed) != 0 }
    } else {
        // No signal during exports or outside a frame. Avoid taking a lock.
        if SHARED.load(Ordering::Acquire).is_null() {
            return if EXPORT.load(Ordering::Acquire) {
                0
            } else {
                crate::aegp::dialogs::abort()
            };
        }
        let _guard = WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
        let pointer = SHARED.load(Ordering::Acquire);
        // SAFETY: Reset cannot return the mapping until this lock is released.
        !pointer.is_null() && unsafe { (*pointer).load(Ordering::Relaxed) != 0 }
    };
    if stopped {
        after_effects_sys::PF_Interrupt_CANCEL as _
    } else {
        0
    }
}
