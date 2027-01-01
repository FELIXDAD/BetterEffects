//! The evaluated line shares the original graph's scale but has no editable points.

use super::{CacheEntry, Piece, Prop, Sampled, TimeAxis, comps, speed_between};
use bae_anim::{AttrOverride, Evaluator};
use bae_model::{Stage, Time};
use bae_motion::query;
use egui::Rect;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const DRAG: Duration = Duration::from_millis(8);
const IDLE: Duration = Duration::from_millis(30);

pub(super) struct Input<'a> {
    pub stage: &'a Stage,
    pub frame: Time,
    pub overrides: Vec<AttrOverride>,
    pub dragging: bool,
    remaining: Cell<Duration>,
}

impl<'a> Input<'a> {
    pub fn new(
        stage: &'a Stage,
        frame: Time,
        overrides: Vec<AttrOverride>,
        dragging: bool,
    ) -> Self {
        Self {
            stage,
            frame,
            overrides,
            dragging,
            remaining: Cell::new(if dragging { DRAG } else { IDLE }),
        }
    }

    pub fn sparse(&self, previous: Option<&CacheEntry>) -> bool {
        self.dragging && previous.is_some_and(|e| e.stamp.sparse || e.elapsed >= DRAG)
    }

    /// An expression may animate an otherwise constant property.
    pub fn constant(&self, p: &Prop, area: Rect) -> Option<Sampled> {
        let v = comps(&query::static_value(&self.stage.prim(&p.path)?, &p.attr)?)?;
        let pieces = (0..p.curves())
            .map(|dim| {
                let y = if p.speed {
                    0.
                } else {
                    v.get(dim).copied().unwrap_or_default()
                };
                Piece {
                    dim,
                    pts: vec![(area.left(), y), (area.right(), y)],
                }
            })
            .collect();
        Some(Sampled::new(pieces, Vec::new()))
    }

    /// Use comp times, including for a stretched layer. Difference on one
    /// side of a key so a held neighbor cannot halve an endpoint's speed.
    pub fn plan(&self, p: &Prop, axis: &TimeAxis, area: Rect, sparse: bool) -> Vec<Point> {
        let (left, right) = (axis.t(area.left()), axis.t(area.right()));
        if left >= right {
            return Vec::new();
        }
        let spacing = if sparse { 20. } else { 5. };
        let mut boundaries = vec![left, right];
        boundaries.extend(
            p.spec
                .keyframes
                .keys()
                .map(|t| p.comp(*t))
                .filter(|&t| left < t && t < right),
        );
        boundaries.sort_unstable();
        boundaries.dedup();
        if sparse {
            // Dense keys would otherwise force two probes per key even
            // when the interval is a single screen pixel.
            let mut last = area.left();
            boundaries.retain(|&t| {
                let x = axis.x(t);
                if t == left || t == right || x - last >= spacing {
                    last = x;
                    true
                } else {
                    false
                }
            });
        }
        // Expressions read the pre-expression value on a 1/1024-frame grid.
        // Match it exactly. A fixed delta gives the wrong rate at most fps.
        let tick = (self.frame.0 as f64 / 1024.).max(1.);
        let index = |t: Time| (t.0 as f64 / tick).round();
        let grid = |i: f64| Time((i * tick).round() as i64);
        let mut points = Vec::new();
        for pair in boundaries.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (((axis.x(b) - axis.x(a)) / spacing).ceil() as i64).clamp(1, 4096);
            let (start, end) = (index(a), index(b));
            for i in 0..=steps {
                let t = if i == steps {
                    b
                } else {
                    a + Time(((b - a).0 as f64 * i as f64 / steps as f64).round() as i64)
                };
                let (lo, hi) = if !p.speed {
                    (t, t)
                } else if start < end {
                    let at = index(t);
                    (grid((at - 1.).max(start)), grid((at + 1.).min(end)))
                } else {
                    (a, b)
                };
                points.push(Point {
                    x: axis.x(t),
                    lo,
                    hi,
                    first: i == 0,
                });
            }
        }
        // Take batches from the end without moving everything left each frame.
        points.reverse();
        points
    }

    /// The budget belongs to the whole graph. A new overlay starts with
    /// one point, then sizes batches using the time actually spent so far.
    pub fn advance(&self, p: &Prop, entry: &mut CacheEntry) {
        let budget = self.remaining.get();
        if entry.todo.is_empty() || budget.is_zero() {
            return;
        }
        let Some(data) = Rc::get_mut(&mut entry.data) else {
            return;
        };
        let start = Instant::now();
        let mut eval = Evaluator::new();
        eval.set_overrides(self.overrides.clone());
        let mut count = 1;
        loop {
            let offset = entry.todo.len().saturating_sub(count);
            let batch = &entry.todo[offset..];
            if append(&mut eval, self.stage, p, batch, data).is_none() {
                entry.todo.clear();
                break;
            }
            entry.todo.truncate(offset);
            let elapsed = start.elapsed();
            if offset == 0 || elapsed >= budget {
                break;
            }
            let remaining = budget - elapsed;
            let fit = remaining.as_secs_f64() / elapsed.as_secs_f64().max(1e-9);
            count = ((fit * count as f64) as usize).clamp(1, (count * 2).min(128));
        }
        let elapsed = start.elapsed();
        entry.elapsed += elapsed;
        self.remaining.set(budget.saturating_sub(elapsed));
        if entry.todo.is_empty() {
            entry.todo = Vec::new();
        }
    }
}

pub(super) struct Point {
    x: f32,
    lo: Time,
    hi: Time,
    first: bool,
}

fn append(
    eval: &mut Evaluator,
    stage: &Stage,
    p: &Prop,
    batch: &[Point],
    data: &mut Sampled,
) -> Option<()> {
    let mut times = Vec::with_capacity(batch.len() * if p.speed { 2 } else { 1 });
    for pt in batch.iter().rev() {
        times.push(pt.lo);
        if p.speed {
            times.push(pt.hi);
        }
    }
    let samples = eval
        .evaluate_attribute_samples(stage, &p.path, &p.attr, &times)
        .ok()?;
    let mut samples = samples.iter();
    let mut read = || {
        let values = comps(samples.next()?)?;
        (values.len() >= p.dims && values.iter().all(|v| v.is_finite())).then_some(values)
    };
    for pt in batch.iter().rev() {
        let first = read()?;
        let values = if p.speed {
            speed_between(p, &first, &read()?, (pt.hi - pt.lo).as_seconds())
        } else {
            first
        };
        if pt.first {
            data.post.extend((0..p.curves()).map(|dim| Piece {
                dim,
                pts: Vec::new(),
            }));
        }
        let from = data.post.len().checked_sub(p.curves())?;
        for line in data.post.get_mut(from..)? {
            line.pts.push((pt.x, *values.get(line.dim)?));
        }
        data.range = data.range_with(values.iter().take(p.curves()).copied());
    }
    Some(())
}
