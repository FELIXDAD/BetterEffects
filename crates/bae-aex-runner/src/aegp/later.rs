//! Frames a plug-in does not wait for: AEGP_RenderAndCheckoutLayerFrame_Async, and the frames a
//! control of its own asks for through its context's manager (AEGP_CheckoutOrRender_…). BAE
//! draws resident requests on project snapshots in the background. Results are delivered on
//! the requesting thread. Opted-in controls get a second DRAW after checkout.

// SDK constants are u32 on macOS and i32 on Windows: casts are uniform.
#![allow(clippy::unnecessary_cast)]

pub(crate) mod draw;

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use after_effects_sys as ae;

use super::{STUB_SLOTS, Stub, bad, by_name, fresh, ok};

type E = ae::A_Err;

struct Request {
    id: u64,
    /// A copy of the options it was asked with: ours.
    options: super::render::Options,
    owner: std::thread::ThreadId,
    job: Option<u32>,
    ready: ae::AEGP_AsyncFrameReadyCallback,
    refcon: usize,
    cancelled: bool,
}

struct Queue {
    pending: VecDeque<Request>,
    // Keep cancellation visible while rendering and don't hold the lock in plug-in code.
    active: Option<(u64, bool)>,
}

fn waiting() -> std::sync::MutexGuard<'static, Queue> {
    static WAITING: Mutex<Queue> = Mutex::new(Queue {
        pending: VecDeque::new(),
        active: None,
    });
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// AEGP_RenderAndCheckoutLayerFrame_Async: a number for it, from 1 on; never 0.
pub(super) unsafe extern "C" fn render_layer(
    options: ae::AEGP_LayerRenderOptionsH,
    ready: ae::AEGP_AsyncFrameReadyCallback,
    refcon: ae::AEGP_AsyncFrameRequestRefcon,
    id: *mut ae::AEGP_AsyncRequestId,
) -> E {
    static NUMBER: AtomicU64 = AtomicU64::new(1);
    // SAFETY: the plug-in's out value.
    let Some(out) = (unsafe { id.as_mut() }) else {
        return bad();
    };
    // SAFETY: the plug-in's handle, which it may dispose of right after.
    let Some(&options) = (unsafe { options.cast::<super::render::Options>().as_ref() }) else {
        return bad();
    };
    if ready.is_none() {
        return bad();
    }
    let job = if crate::general::stays() {
        options.begin()
    } else {
        None
    };
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    waiting().pending.push_back(Request {
        id: number,
        options,
        owner: std::thread::current().id(),
        job,
        ready,
        refcon: refcon as usize,
        cancelled: false,
    });
    *out = number as ae::AEGP_AsyncRequestId;
    ok()
}

/// AEGP_CancelAsyncRequest: the callback still owns a receipt to check in.
pub(super) unsafe extern "C" fn cancel(id: ae::AEGP_AsyncRequestId) -> E {
    let mut queue = waiting();
    if let Some((_, cancelled)) = queue.active.as_mut().filter(|(n, _)| *n == id as u64) {
        *cancelled = true;
    } else if let Some(request) = queue.pending.iter_mut().find(|r| r.id == id as u64) {
        request.cancelled = true;
    }
    ok()
}

/// Only deliver the batch present at entry. A callback can cancel a later request or submit
/// another one, and can even re-enter the host while the first batch is being delivered.
pub(crate) fn deliver() {
    let mut queue = waiting();
    if queue.active.is_some() {
        return;
    }
    for _ in 0..queue.pending.len() {
        let Some(mut request) = queue.pending.pop_front() else {
            break;
        };
        if request.owner != std::thread::current().id() {
            queue.pending.push_back(request);
            continue;
        }
        queue.active = Some((request.id, request.cancelled));
        drop(queue);
        let mut receipt = std::ptr::null_mut();
        let mut err = ok();
        if let Some(job) = request.job {
            if request.cancelled {
                let _ = super::idle::run(&format!("app.__takeFrame({job}, null)"));
            } else {
                match request.options.collect(job, false) {
                    Ok(Some(frame)) => receipt = frame,
                    Err(e) => err = e,
                    Ok(None) => {
                        queue = waiting();
                        request.cancelled = queue.active.is_some_and(|(_, cancelled)| cancelled);
                        // Keep submission order, even when the next request
                        // was cancelled and this one has not finished yet.
                        queue.pending.push_front(request);
                        break;
                    }
                }
            }
        } else if !request.cancelled {
            let options = std::ptr::from_mut(&mut request.options).cast();
            // SAFETY: local options and out value, both live through this call.
            err = unsafe {
                super::render::render_layer(options, None, std::ptr::null_mut(), &mut receipt)
            };
        }
        let cancelled = waiting().active.is_some_and(|(_, cancelled)| cancelled);
        if cancelled {
            // AE 26.2.1 returns 517 with a non-null receipt. The caller
            // checks it in normally, even if rendering never began.
            if receipt.is_null() {
                receipt = super::render::Receipt::give(
                    std::ptr::null_mut(),
                    ae::A_LRect {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                );
            }
            err = ae::PF_Interrupt_CANCEL as E;
        }
        if let Some(ready) = request.ready {
            let id = request.id as ae::AEGP_AsyncRequestId;
            let cancelled = ae::A_Boolean::from(cancelled);
            // SAFETY: the plug-in's callback and refcon. It owns any non-null receipt now.
            unsafe { ready(id, cancelled, err, receipt, request.refcon as _) };
        }
        queue = waiting();
    }
    queue.active = None;
}

/// PF_GetContextAsyncManager: something that stands for the context.
pub(crate) unsafe extern "C" fn manager(
    _: *mut ae::PF_InData,
    extra: *mut ae::PF_EventExtra,
    out: *mut ae::PF_AsyncManagerP,
) -> ae::PF_Err {
    // SAFETY: the event the plug-in was given, and its out value.
    match unsafe { (extra.as_ref(), fresh(out)) } {
        (Some(extra), Some(out)) if !extra.contextH.is_null() => {
            *out = extra.contextH.cast();
            ok()
        }
        _ => bad(),
    }
}

unsafe extern "C" fn item_frame(
    manager: ae::PF_AsyncManagerP,
    purpose: ae::A_u_long,
    options: ae::AEGP_RenderOptionsH,
    receipt: *mut ae::AEGP_FrameReceiptH,
) -> E {
    if manager.is_null() {
        return bad();
    }
    // SAFETY: our options, alive during checkout, and a writable result.
    let (Some(copy), Some(out)) = (unsafe {
        (
            options.cast::<super::pictures::Asked>().as_ref(),
            fresh(receipt),
        )
    }) else {
        return bad();
    };
    if let Some(result) = draw::ask(manager, purpose, draw::Frame::Item(*copy), out) {
        return result;
    }
    // SAFETY: the plug-in's handle and out value.
    unsafe { super::pictures::render(options, None, std::ptr::null_mut(), receipt) }
}

unsafe extern "C" fn layer_frame(
    manager: ae::PF_AsyncManagerP,
    purpose: ae::A_u_long,
    options: ae::AEGP_LayerRenderOptionsH,
    receipt: *mut ae::AEGP_FrameReceiptH,
) -> E {
    if manager.is_null() {
        return bad();
    }
    // SAFETY: our options, alive during checkout, and a writable result.
    let (Some(copy), Some(out)) = (unsafe {
        (
            options.cast::<super::render::Options>().as_ref(),
            fresh(receipt),
        )
    }) else {
        return bad();
    };
    if let Some(result) = draw::ask(manager, purpose, draw::Frame::Layer(*copy), out) {
        return result;
    }
    // SAFETY: the plug-in's handle and out value.
    unsafe { super::render::render_layer(options, None, std::ptr::null_mut(), receipt) }
}

static TABLES: Mutex<Vec<(i32, &'static [Stub; STUB_SLOTS])>> = Mutex::new(Vec::new());

/// The Render Async Manager suite at `version`.
pub(super) fn suite(version: i32) -> Option<*const c_void> {
    type Item = unsafe extern "C" fn(
        ae::PF_AsyncManagerP,
        ae::A_u_long,
        ae::AEGP_RenderOptionsH,
        *mut ae::AEGP_FrameReceiptH,
    ) -> E;
    type Layer = unsafe extern "C" fn(
        ae::PF_AsyncManagerP,
        ae::A_u_long,
        ae::AEGP_LayerRenderOptionsH,
        *mut ae::AEGP_FrameReceiptH,
    ) -> E;
    let given = [
        (
            "AEGP_CheckoutOrRender_ItemFrame_AsyncManager",
            slot!(item_frame, Item),
        ),
        (
            "AEGP_CheckoutOrRender_LayerFrame_AsyncManager",
            slot!(layer_frame, Layer),
        ),
    ];
    by_name(ae::kAEGPRenderAsyncManagerSuite, version, &given, &TABLES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_checkouts_keep_polling_without_reissuing_a_pending_frame() {
        let _one = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        static TOLD: AtomicU64 = AtomicU64::new(0);
        unsafe extern "C" fn ready(
            id: ae::AEGP_AsyncRequestId,
            cancelled: ae::A_Boolean,
            err: E,
            receipt: ae::AEGP_FrameReceiptH,
            _: ae::AEGP_AsyncFrameRequestRefcon,
        ) -> E {
            if err == ok() && cancelled == 0 && !receipt.is_null() {
                TOLD.store(id as u64, Ordering::Relaxed);
                // SAFETY: this callback owns the receipt.
                unsafe { super::super::render::checkin(receipt) };
            }
            ok()
        }
        let mut asked = 0;
        let mut service = |source: &str| {
            if source.contains("o.__beginFrame(0, 1, 8)") {
                return Ok("316".into());
            }
            if source.contains("__takeFrame(316,") {
                asked += 1;
                if asked == 1 {
                    return Ok(String::new());
                }
                let path = source
                    .split_once(", ")
                    .unwrap()
                    .1
                    .strip_suffix(')')
                    .unwrap();
                let path: String = serde_json::from_str(path).unwrap();
                std::fs::write(path, [0, 128, 0, 255]).unwrap();
                return Ok("1 1 0 0".into());
            }
            Err(format!("unexpected script {source}"))
        };
        super::super::script::with_idle(None, 91310, &mut service, || {
            let raw = super::super::render::some_options();
            // SAFETY: live test allocation with exactly one owner. Take back that ownership.
            let options = unsafe { Box::from_raw(raw.cast::<super::super::render::Options>()) };
            let job = options.begin().unwrap();
            waiting().pending.push_back(Request {
                id: 511,
                job: Some(job),
                options: *options,
                owner: std::thread::current().id(),
                ready: Some(ready),
                refcon: 0,
                cancelled: false,
            });
            deliver();
            assert_eq!(TOLD.load(Ordering::Relaxed), 0);
            deliver();
            assert_eq!(TOLD.load(Ordering::Relaxed), 511);
            deliver();
        });
        assert_eq!(asked, 2);
    }

    /// A request is answered later, once: with what became of it, or that it was cancelled.
    #[test]
    fn frames_nobody_waits_for_come_later() {
        let _guard = crate::host::ONE_CALL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        static SECOND: AtomicU64 = AtomicU64::new(0);
        static SAID: Mutex<Vec<(u64, bool, bool, usize)>> = Mutex::new(Vec::new());
        unsafe extern "C" fn ready(
            id: ae::AEGP_AsyncRequestId,
            cancelled: ae::A_Boolean,
            err: E,
            receipt: ae::AEGP_FrameReceiptH,
            refcon: ae::AEGP_AsyncFrameRequestRefcon,
        ) -> E {
            if refcon as usize == 5 {
                // SAFETY: the number of the next outstanding request from this test.
                unsafe { cancel(SECOND.load(Ordering::Relaxed) as _) };
                deliver();
            }
            // Case 108: AE returns a checkable receipt and 517 even for
            // cancellations. Check in here, and assert outside the FFI call.
            let checked = !receipt.is_null()
                // SAFETY: this callback owns the single delivered receipt.
                && unsafe { super::super::render::checkin(receipt) } == ok();
            let matches = if cancelled != 0 {
                checked && err == 517
            } else {
                !checked && err != ok()
            };
            let said = (id as u64, cancelled != 0, matches, refcon as usize);
            SAID.lock().unwrap().push(said);
            ok()
        }
        let ask = |refcon: usize| {
            let options = super::super::render::some_options();
            let mut id = 0;
            // SAFETY: options of ours, a function and an out value of this test.
            let e = unsafe { render_layer(options, Some(ready), refcon as _, &mut id) };
            assert_eq!(e, ok());
            // SAFETY: made above.
            unsafe { super::super::render::dispose_options(options) };
            id
        };
        let (one, two, three) = (ask(5), ask(6), ask(7));
        SECOND.store(two as u64, Ordering::Relaxed);
        assert!(one != 0 && one != two && SAID.lock().unwrap().is_empty());
        // SAFETY: a number.
        assert_eq!(unsafe { cancel(three) }, ok());
        std::thread::spawn(deliver).join().unwrap();
        assert!(SAID.lock().unwrap().is_empty());
        deliver();
        deliver();
        // (There is no project here to draw the first one of.)
        let said = [
            (one as u64, false, true, 5),
            (two as u64, true, true, 6),
            (three as u64, true, true, 7),
        ];
        assert_eq!(*SAID.lock().unwrap(), said);
    }
}
