//! Bound CPU lookahead independently of GPU memory. Each lane owns one
//! evaluator (including its expression caches). The submitter consumes the
//! frames in order. They are evaluated up to a second before they are drawn:
//! what footage they show is known then and can be ready ([`Coming`]).
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, Scope};

use rustc_hash::FxHashMap;

use super::{CompEvaluator, ExportJob, RenderError};
use crate::footage::Coming;
use crate::{LayerContent, RenderComp};

pub(super) struct Prepared {
    pub comp: RenderComp,
    pub warnings: Vec<String>,
    pub samples: Arc<bae_anim::ImageSamples>,
}

/// Frames evaluated ahead at most, and layers in all of them together: a comp of ten
/// thousand has only as many frames ahead as there are lanes.
const FRAMES: usize = 24;
const LAYERS: usize = 24_000;

/// How far the export is, and how far the lanes may go beyond that.
struct Progress {
    /// `(drawn, wanted)`: the frame drawn next (`usize::MAX` once the export
    /// has ended), and the highest frame index requested by [`Frames::frame`]
    /// or [`Frames::peek_comp`].
    state: Mutex<(usize, usize)>,
    moved: Condvar,
    ahead: AtomicUsize,
}

impl Progress {
    fn set(&self, drawn: usize) {
        let mut state = self.state.lock().unwrap();
        state.0 = drawn;
        if drawn != usize::MAX {
            state.1 = state.1.max(drawn);
        }
        self.moved.notify_all();
    }

    /// Raises the lookahead floor so peeking frame `index` can never deadlock
    /// even if `ahead` shrank for a very large comp.
    fn want(&self, index: usize) {
        let mut state = self.state.lock().unwrap();
        if state.0 != usize::MAX && index > state.1 {
            state.1 = index;
            self.moved.notify_all();
        }
    }

    /// Waits until frame `index` may be evaluated: no more once the export has ended.
    fn reaches(&self, index: usize) -> bool {
        let mut state = self.state.lock().unwrap();
        loop {
            let (drawn, wanted) = *state;
            if drawn == usize::MAX {
                return false;
            }
            let limit = drawn
                .saturating_add(self.ahead.load(Ordering::Relaxed))
                .max(wanted);
            if index <= limit {
                return true;
            }
            state = self.moved.wait(state).unwrap();
        }
    }
}

type Lane = Receiver<Result<Prepared, RenderError>>;

/// The frames of an export, evaluated ahead.
pub(super) struct Frames {
    lanes: Vec<Lane>,
    /// Next frame index each lane's receiver will yield.
    next_on_lane: Vec<usize>,
    /// Frames already received from worker lanes (via [`Self::peek_comp`]) and
    /// waiting to be consumed in order by [`Self::frame`].
    buffer: FxHashMap<usize, Result<Prepared, RenderError>>,
    progress: Arc<Progress>,
    /// Until the export has ended: the lanes are done before the last pictures are ready.
    coming: Option<Arc<Coming>>,
}

impl Frames {
    /// Nobody evaluates them ahead.
    pub(super) fn is_empty(&self) -> bool {
        self.lanes.is_empty()
    }

    /// Receives from `index`'s lane until `index` is buffered (or the lane ends).
    fn ensure(&mut self, index: usize) {
        let count = self.lanes.len();
        if count == 0 || self.buffer.contains_key(&index) {
            return;
        }
        let lane = index % count;
        if index < self.next_on_lane[lane] {
            return;
        }
        self.progress.want(index);
        while self.next_on_lane[lane] <= index {
            let next = self.next_on_lane[lane];
            match self.lanes[lane].recv() {
                Ok(result) => {
                    self.buffer.insert(next, result);
                    self.next_on_lane[lane] = next + count;
                }
                Err(_) => break,
            }
        }
    }

    /// Frame `index`, which comes after the one asked for before; `None` when its lane
    /// has ended.
    pub(super) fn frame(&mut self, index: usize) -> Option<Result<Prepared, RenderError>> {
        self.progress.set(index);
        self.ensure(index);
        self.buffer.remove(&index)
    }

    /// Borrows the pre-evaluated [`RenderComp`] for frame `index` without
    /// consuming it, when workers are active, frame `index` evaluated cleanly,
    /// and its expressions made no `sampleImage` requests that require GPU
    /// readback before the comp is final.
    pub(super) fn peek_comp(&mut self, index: usize) -> Option<&RenderComp> {
        self.ensure(index);
        match self.buffer.get(&index) {
            Some(Ok(prepared)) if !prepared.samples.has_requests() => Some(&prepared.comp),
            _ => None,
        }
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.progress.set(usize::MAX);
    }
}

fn layers(comp: &RenderComp) -> usize {
    let inner = comp.layers.iter().map(|layer| match &layer.content {
        LayerContent::Comp(inner) => layers(inner),
        _ => 0,
    });
    comp.layers.len() + inner.sum::<usize>()
}

pub(super) fn workers<'s, 'env>(
    scope: &'s Scope<'s, 'env>,
    evaluator: &dyn CompEvaluator,
    job: &ExportJob<'env>,
    depth: usize,
    coming: Option<Coming>,
) -> Result<Frames, RenderError> {
    let count = thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(1)
        .min(depth)
        .min(job.times.len());
    let mut frames = Frames {
        lanes: Vec::new(),
        next_on_lane: Vec::new(),
        buffer: FxHashMap::default(),
        progress: Arc::new(Progress {
            state: Mutex::new((0, 0)),
            moved: Condvar::new(),
            ahead: AtomicUsize::new(FRAMES),
        }),
        coming: coming.map(Arc::new),
    };
    if count < 2 {
        return Ok(frames);
    }
    let Some(evaluators) = (0..count)
        .map(|_| evaluator.worker())
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(frames);
    };
    let (stage, path, times) = (job.stage, job.comp, job.times);
    for (lane, mut worker) in evaluators.into_iter().enumerate() {
        let (tx, rx): (Sender<_>, Lane) = channel();
        let (progress, coming) = (frames.progress.clone(), frames.coming.clone());
        thread::Builder::new()
            .name(format!("bae-export-eval-{lane}"))
            .spawn_scoped(scope, move || {
                for (index, (_, time)) in times.iter().enumerate().skip(lane).step_by(count) {
                    if !progress.reaches(index) {
                        break;
                    }
                    let samples = Arc::new(bae_anim::ImageSamples::new());
                    worker.set_image_samples(Some(samples.clone()));
                    let result = worker.evaluate(stage, path, *time).map(|comp| Prepared {
                        comp,
                        warnings: worker.take_warnings(),
                        samples,
                    });
                    if let Ok(Prepared { comp, .. }) = &result {
                        let ahead = (LAYERS / layers(comp).max(1)).clamp(count, FRAMES);
                        progress.ahead.store(ahead, Ordering::Relaxed);
                        let drawn = progress.state.lock().unwrap().0;
                        if drawn != usize::MAX
                            && let Some(coming) = &coming
                        {
                            coming.look(index, drawn, comp);
                        }
                    }
                    if tx.send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| RenderError::Other(format!("starting frame worker: {e}")))?;
        frames.lanes.push(rx);
        frames.next_on_lane.push(lane);
    }
    Ok(frames)
}
