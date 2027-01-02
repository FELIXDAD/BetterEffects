//! Gradient geometry shared by PDF shading and native Illustrator fills.

use bae_vector::kurbo::{Affine, Point};
use bae_vector::{Gradient, GradientKind, GradientStop};

/// The radial gradient that `m` makes of a circle (`x y radius`) with its first colour at
/// `focal`. An ellipse is a circle with the gradient's Scale and Rotation.
pub fn radial(
    m: Affine,
    [cx, cy, cr]: [f64; 3],
    focal: Point,
    stops: Vec<GradientStop>,
) -> Option<Gradient> {
    let (turned, long, short) = ellipse(m);
    let transform = if (short / long - 1.0).abs() > 0.01 && short > 1e-6 {
        Affine::rotate(turned) * Affine::scale_non_uniform(1.0, short / long)
    } else {
        Affine::IDENTITY
    };
    let back = transform.inverse();
    let start = back * (m * Point::new(cx, cy));
    let focal = back * (m * focal);
    let end = if transform == Affine::IDENTITY {
        m * Point::new(cx + cr, cy)
    } else {
        start + bae_vector::kurbo::Vec2::new(cr * long, 0.0)
    };
    let radius = (end - start).hypot();
    let off = focal - start;
    let (highlight_length, highlight_angle) = if radius > 0.0 && off.hypot() > 1e-6 {
        let len = (off.hypot() / radius * 100.0).min(99.0);
        let dir = (end - start).atan2().to_degrees();
        let ang = off.atan2().to_degrees() - dir;
        (round3(len), round3(normalize_deg(ang)))
    } else {
        (0.0, 0.0)
    };
    radius.is_finite().then_some(Gradient {
        kind: GradientKind::Radial {
            highlight_length,
            highlight_angle,
        },
        start,
        end,
        stops,
        transform,
    })
}

/// The ellipse `m` makes of a circle of radius 1: how far it is turned (radians), its longer
/// and its shorter half axis.
fn ellipse(m: Affine) -> (f64, f64, f64) {
    let [a, b, c, d, ..] = m.as_coeffs();
    let (e, f, g, h) = ((a + d) / 2.0, (a - d) / 2.0, (b + c) / 2.0, (b - c) / 2.0);
    let (q, r) = (e.hypot(h), f.hypot(g));
    let turned = (h.atan2(e) + g.atan2(f)) / 2.0;
    (turned, (q + r).max(1e-12), (q - r).abs())
}

/// Adds to `out` the places between `ends` where `color` is not on the line between theirs.
pub fn bend(color: &dyn Fn(f64) -> [f32; 4], ends: [f64; 2], depth: usize, out: &mut Vec<f64>) {
    let middle = (ends[0] + ends[1]) / 2.0;
    let (a, b, c) = (color(ends[0]), color(ends[1]), color(middle));
    let off = (0..4).map(|i| ((a[i] + b[i]) / 2.0 - c[i]).abs());
    if depth == 0 || off.fold(0.0, f32::max) < 0.012 {
        return;
    }
    out.push(middle);
    bend(color, [ends[0], middle], depth - 1, out);
    bend(color, [middle, ends[1]], depth - 1, out);
}

/// How much of the second colour Illustrator has at `t` between two stops, with the colours
/// half and half at `middle`.
pub fn midway(t: f64, middle: f64) -> f64 {
    let middle = middle.clamp(0.01, 0.99);
    if middle <= 0.5 {
        1.0 - (1.0 - t).powf(0.5f64.ln() / (1.0 - middle).ln())
    } else {
        t.powf(0.5f64.ln() / middle.ln())
    }
}

#[inline]
pub fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

#[inline]
pub fn normalize_deg(mut a: f64) -> f64 {
    while a > 180.0 {
        a -= 360.0;
    }
    while a <= -180.0 {
        a += 360.0;
    }
    a
}
