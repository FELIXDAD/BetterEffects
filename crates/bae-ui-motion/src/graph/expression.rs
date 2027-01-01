//! The evaluated line shares the original graph's scale but has no editable points.

use super::{Piece, Prop, Sampled, TimeAxis, comps, speed_between};
use bae_anim::{AttrOverride, Evaluator};
use bae_model::{Stage, Time};
use bae_motion::query;
use egui::Rect;

pub(super) struct Input<'a> {
    pub stage: &'a Stage,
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
        let mut eval = Evaluator::new();
        eval.set_overrides(self.overrides.clone());
        let mut read = |t| {
            let value = eval
                .evaluate_attribute(self.stage, &p.path, &p.attr, t)
                .ok()?;
            let values = comps(&value)?;
            (values.len() >= p.dims && values.iter().all(|v| v.is_finite())).then_some(values)
        };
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
        let mut result = Vec::new();
        for pair in boundaries.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = (((axis.x(b) - axis.x(a)) / 5.).ceil() as i64).clamp(1, 256);
            let mut pieces: Vec<_> = (0..p.curves())
                .map(|dim| Piece {
                    dim,
                    pts: Vec::with_capacity(steps as usize + 1),
                })
                .collect();
            let step = Time(
                (Time::FLICKS_PER_SECOND / 10_000)
                    .min((b - a).0 / 1000)
                    .max(1),
            );
            for i in 0..=steps {
                let t = if i == steps {
                    b
                } else {
                    a + Time(((b - a).0 as f64 * i as f64 / steps as f64).round() as i64)
                };
                let values = if p.speed {
                    let lo = (t - step).max(a);
                    let hi = (t + step).min(b);
                    speed_between(p, &read(lo)?, &read(hi)?, (hi - lo).as_seconds())
                } else {
                    read(t)?
                };
                for line in &mut pieces {
                    line.pts.push((axis.x(t), *values.get(line.dim)?));
                }
            }
            result.extend(pieces);
        }
        Some(result)
    }
}
