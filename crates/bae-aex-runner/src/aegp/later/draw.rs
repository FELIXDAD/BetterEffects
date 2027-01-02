//! One control's passive DRAW and its redraw, on the runner's event thread.
//! Only values are kept after the first callback. Render while its input
//! session is still available, then offer the answers to the second DRAW.
use super::{E, ae, bad, ok};
use crate::aegp::{pictures, render};
use std::cell::RefCell;
use std::ptr::null_mut;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Frame {
    Item(pictures::Asked),
    Layer(render::Options),
}

// AE 26.2.1 returned null receipts for five distinct purposes and
// a repeated first purpose in the same DRAW. Keep the byte limit below.
const MAX_PURPOSES: usize = 5;

struct Request {
    purpose: u32,
    frame: Frame,
    receipt: ae::AEGP_FrameReceiptH,
    job: Option<u32>,
    error: E,
}

impl Request {
    fn render(&mut self) {
        if let Some(job) = self.job.take() {
            let result = match &self.frame {
                Frame::Item(o) => o.collect(job),
                Frame::Layer(o) => o.collect(job, true),
            };
            match result {
                Ok(Some(frame)) => self.receipt = frame,
                Ok(None) => self.error = bad(),
                Err(e) => self.error = e,
            }
            return;
        }
        // SAFETY: private copies of the host's options, valid until the
        // render returns. Neither render retains or frees the options.
        unsafe {
            self.error = match &mut self.frame {
                Frame::Item(o) => {
                    pictures::render((&raw mut *o).cast(), None, null_mut(), &mut self.receipt)
                }
                Frame::Layer(o) => {
                    render::render_layer((&raw mut *o).cast(), None, null_mut(), &mut self.receipt)
                }
            };
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(id) = self.job.take() {
            let _ = crate::aegp::idle::run(&format!("app.__takeFrame({id}, null)"));
        }
        if !self.receipt.is_null() {
            // SAFETY: no redraw took ownership of this receipt.
            unsafe { render::checkin(self.receipt) };
        }
    }
}

/// Owned by one editor, including across redraws. Nothing here refers to a
/// client address, a parameter list or the previous interactive session.
pub(crate) struct Cache {
    revision: u64,
    when: crate::host::When,
    entries: Vec<Request>,
    remaining: usize,
}

impl Cache {
    pub(crate) fn for_draw(
        previous: Option<Box<Self>>,
        revision: u64,
        when: crate::host::When,
    ) -> Option<Box<Self>> {
        if revision == 0 {
            return None;
        }
        if let Some(old) = previous.filter(|c| c.revision == revision && c.when == when) {
            return Some(old);
        }
        Some(Box::new(Self {
            revision,
            when,
            entries: Vec::new(),
            remaining: 8 * 1024 * 1024,
        }))
    }

    fn keep(&mut self, q: &Request) {
        if self.entries.len() >= MAX_PURPOSES || q.error != ok() {
            return;
        }
        // SAFETY: the pending request still owns the render's receipt.
        if let Some(receipt) = unsafe { render::Receipt::share(q.receipt, &mut self.remaining) } {
            self.entries.push(Request {
                purpose: q.purpose,
                frame: q.frame,
                receipt,
                job: None,
                error: ok(),
            });
        }
    }
}

struct Batch {
    context: ae::PF_ContextH,
    requests: Vec<Request>,
    cache: Option<Box<Cache>>,
    redraw: bool,
}

thread_local! {
    static DRAW: RefCell<Option<Batch>> = const { RefCell::new(None) };
}

/// Return to the previous context on every exit, including a failed draw.
pub(crate) struct Draw(Option<Batch>);

impl Draw {
    pub(crate) fn begin(context: ae::PF_ContextH, cache: Option<Box<Cache>>) -> Self {
        Self(DRAW.replace(Some(Batch {
            context,
            cache,
            requests: Vec::new(),
            redraw: false,
        })))
    }

    pub(crate) fn completed(self) -> Option<Box<Cache>> {
        DRAW.with_borrow_mut(|slot| slot.as_mut()?.cache.take())
    }

    pub(crate) fn redraw(&self) -> bool {
        DRAW.with_borrow(|slot| slot.as_ref().is_some_and(|b| b.redraw))
    }
}

impl Drop for Draw {
    fn drop(&mut self) {
        DRAW.set(self.0.take());
    }
}

/// Called after the plug-in has returned but before its call goes out of scope.
pub(crate) fn finish(context: ae::PF_ContextH) {
    let Some(mut batch) = DRAW.take() else { return };
    if batch.context == context && !batch.redraw && !batch.requests.is_empty() {
        for request in &mut batch.requests {
            request.render();
        }
        batch.redraw = true;
    }
    DRAW.set(Some(batch));
}

/// None keeps the ordinary synchronous path outside DRAW, for controls
/// without the flag and for further requests made during the redraw.
pub(super) fn ask(
    manager: ae::PF_AsyncManagerP,
    purpose: u32,
    frame: Frame,
    out: &mut ae::AEGP_FrameReceiptH,
) -> Option<E> {
    let mut begin = false;
    let answer = DRAW.with_borrow_mut(|slot| {
        let batch = slot.as_mut()?;
        if batch.context.cast() != manager {
            return Some(bad());
        }
        let same = |q: &Request| q.purpose == purpose && q.frame == frame;
        if let Some(cache) = &batch.cache
            && let Some(hit) = cache.entries.iter().find(|q| same(q))
        {
            let mut unlimited = usize::MAX;
            // SAFETY: a completed cache entry owns its receipt until eviction.
            *out = unsafe { render::Receipt::share(hit.receipt, &mut unlimited) }?;
            return Some(ok());
        }
        if batch.redraw {
            let at = batch.requests.iter().position(same)?;
            let answer = &mut batch.requests[at];
            if let Some(cache) = &mut batch.cache {
                cache.keep(answer);
            }
            // The same purpose may be checked out twice during this DRAW,
            // even without a persistent editor cache. Hand out independent
            // receipts without rendering again after the first checkin.
            let mut unlimited = usize::MAX;
            // SAFETY: this batch owns the completed frame until DRAW ends.
            if let Some(copy) = unsafe { render::Receipt::share(answer.receipt, &mut unlimited) } {
                *out = copy;
                return Some(answer.error);
            }
            // A bounds-only receipt has no shareable world.
            let mut answer = batch.requests.swap_remove(at);
            *out = std::mem::replace(&mut answer.receipt, null_mut());
            return Some(answer.error);
        }
        if !batch.requests.iter().any(same) {
            // Bound the number of full worlds held at once. Serve overflow
            // with the pre-existing immediate checkout.
            if batch.requests.len() >= MAX_PURPOSES {
                return None;
            }
            begin = true;
            batch.requests.push(Request {
                job: None,
                purpose,
                frame,
                receipt: null_mut(),
                error: ok(),
            });
        }
        // A pending request gives the caller nothing to check in. A non-null
        // receipt with no world would be mistaken for a completed render.
        *out = null_mut();
        Some(ok())
    });
    if begin {
        // Starting the job can run host code. Do not retain the thread-local borrow.
        let job = match &frame {
            Frame::Item(o) => o.begin(),
            Frame::Layer(o) => o.begin(),
        };
        DRAW.with_borrow_mut(|slot| {
            if let Some(batch) = slot
                && let Some(request) = batch
                    .requests
                    .iter_mut()
                    .find(|r| r.frame == frame && r.purpose == purpose)
            {
                request.job = job;
            }
        });
    }
    answer
}

#[test]
fn the_first_checkout_starts_one_job_before_the_control_returns() {
    use crate::aegp::script;
    use std::cell::Cell;
    let _guard = crate::host::ONE_CALL
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let phase = Cell::new(0);
    let mut service = |source: &str| {
        if source.contains("o.__beginFrame(0, 1, 8)") {
            assert_eq!(phase.replace(1), 0);
            return Ok("7".into());
        }
        let path = source
            .split_once("__takeFrame(7, ")
            .unwrap()
            .1
            .strip_suffix(", true)")
            .unwrap();
        assert_eq!(phase.replace(2), 1);
        let path: String = serde_json::from_str(path).unwrap();
        std::fs::write(path, [0, 0, 255, 255]).unwrap();
        Ok("1 1 0 0".into())
    };
    script::with_idle(None, 2345, &mut service, || {
        let options = render::some_options();
        // SAFETY: sole owner of these private options.
        let frame = Frame::Layer(unsafe { *Box::from_raw(options.cast::<render::Options>()) });
        let mut token = 0u8;
        let context = std::ptr::from_mut(&mut token).cast();
        let scoped = Draw::begin(context, None);
        let checkout = || {
            let mut receipt = null_mut();
            assert_eq!(ask(context.cast(), 44, frame, &mut receipt), Some(ok()));
            assert_eq!(!receipt.is_null(), scoped.redraw());
            if !receipt.is_null() {
                // SAFETY: the completed receipt belongs to this caller.
                assert_eq!(unsafe { render::checkin(receipt) }, ok());
            }
        };
        checkout();
        checkout();
        assert_eq!(phase.get(), 1);
        finish(context);
        assert!(scoped.redraw());
        checkout();
        checkout();
        assert_eq!(phase.get(), 2);
    });
}
