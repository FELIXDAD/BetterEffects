//! The evaluated line shares the original graph's scale but has no editable points.

use super::{Piece, Prop, Sampled, TimeAxis, comps, speed_between};
use bae_anim::{AttrOverride, Evaluator};
use bae_model::{Stage, Time};
use bae_motion::query;
use egui::Rect;

pub(super) struct Input<'a> {
    pub stage: &'a Stage,
    pub frame: Time,
    pub overrides: Vec<AttrOverride>,
}

impl Input<'_> {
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
    pub fn sample(&self, p: &Prop, axis: &TimeAxis, area: Rect) -> Option<Vec<Piece>> {
        let (left, right) = (axis.t(area.left()), axis.t(area.right()));
        if left >= right {
            return None;
        }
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
        // Expressions read the pre-expression value on a 1/1024-frame grid.
        // Match it exactly. A fixed delta gives the wrong rate at most fps.
        let tick = (self.frame.0 as f64 / 1024.).max(1.);
        let index = |t: Time| (t.0 as f64 / tick).round();
        let grid = |i: f64| Time((i * tick).round() as i64);
        let mut times = Vec::new();
        let mut segments = Vec::new();
        for pair in boundaries.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (((axis.x(b) - axis.x(a)) / 5.).ceil() as i64).clamp(1, 256);
            let mut points = Vec::with_capacity(steps as usize + 1);
            let (start, end) = (index(a), index(b));
            for i in 0..=steps {
                let t = if i == steps {
                    b
                } else {
                    a + Time(((b - a).0 as f64 * i as f64 / steps as f64).round() as i64)
                };
                if p.speed {
                    let at = index(t);
                    let (lo, hi) = if start < end {
                        (grid((at - 1.).max(start)), grid((at + 1.).min(end)))
                    } else {
                        (a, b)
                    };
                    times.extend([lo, hi]);
                    points.push((axis.x(t), (hi - lo).as_seconds()));
                } else {
                    times.push(t);
                    points.push((axis.x(t), 0.));
                }
            }
            segments.push(points);
        }
        let mut eval = Evaluator::new();
        eval.set_overrides(self.overrides.clone());
        let samples = eval
            .evaluate_attribute_samples(self.stage, &p.path, &p.attr, &times)
            .ok()?;
        let mut samples = samples.iter();
        let mut read = || {
            let values = comps(samples.next()?)?;
            (values.len() >= p.dims && values.iter().all(|v| v.is_finite())).then_some(values)
        };
        let mut result = Vec::new();
        for points in segments {
            let mut pieces: Vec<_> = (0..p.curves())
                .map(|dim| Piece {
                    dim,
                    pts: Vec::with_capacity(points.len()),
                })
                .collect();
            for (x, dt) in points {
                let first = read()?;
                let values = if p.speed {
                    speed_between(p, &first, &read()?, dt)
                } else {
                    first
                };
                for line in &mut pieces {
                    line.pts.push((x, *values.get(line.dim)?));
                }
            }
            result.extend(pieces);
        }
        Some(result)
    }
}
