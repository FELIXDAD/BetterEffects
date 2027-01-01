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

// AE 26.2.1 returned pending receipts for five distinct purposes and
// a repeated first purpose in the same DRAW. Keep the byte limit below.
const MAX_PURPOSES: usize = 5;

struct Request {
    purpose: u32,
    frame: Frame,
    receipt: ae::AEGP_FrameReceiptH,
    error: E,
}

impl Request {
    fn render(&mut self) {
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
    DRAW.with_borrow_mut(|slot| {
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
            let mut answer = batch.requests.swap_remove(at);
            if let Some(cache) = &mut batch.cache {
                cache.keep(&answer);
            }
            *out = std::mem::replace(&mut answer.receipt, null_mut());
            return Some(answer.error);
        }
        if !batch.requests.iter().any(same) {
            // Bound the number of full worlds held at once. Serve overflow
            // with the pre-existing immediate checkout.
            if batch.requests.len() >= MAX_PURPOSES {
                return None;
            }
            batch.requests.push(Request {
                purpose,
                frame,
                receipt: null_mut(),
                error: ok(),
            });
        }
        // A pending checkout is still a receipt the plug-in must check in.
        *out = render::Receipt::give(
            null_mut(),
            ae::A_LRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
        );
        Some(ok())
    })
}
