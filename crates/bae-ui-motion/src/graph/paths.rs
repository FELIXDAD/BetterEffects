//! Path progress between two shapes is independent of vertex count and distances.

use super::{Piece, Prop, Sampled, Side, TimeAxis, ease_of};
use bae_model::{Interpolation, Keyframe};
use egui::Rect;

/// AE's path speeds use the whole segment as the time unit. A straight
/// interpolation has speed 1 even when it lasts several seconds.
fn speed(a: &Keyframe, b: &Keyframe, u: f64) -> f64 {
    if u <= 0. {
        return if a.interp_out == Interpolation::Bezier {
            ease_of(a, Side::Out, 0).speed
        } else {
            1.
        };
    }
    if u >= 1. {
        return if b.interp_in == Interpolation::Bezier {
            ease_of(b, Side::In, 0).speed
        } else {
            1.
        };
    }
    if a.interp_out == Interpolation::Linear && b.interp_in == Interpolation::Linear {
        return 1.;
    }
    let h = 1e-5_f64.min(u).min(1. - u);
    (bae_anim::progress(a, b, 1., u + h) - bae_anim::progress(a, b, 1., u - h)) / (2. * h)
}

pub(super) fn sample(p: &Prop, axis: &TimeAxis, area: Rect, rates: bool) -> Sampled {
    let mut pieces = Vec::new();
    let mut keys = Vec::new();
    let mut arriving = Vec::new();
    let mut iter = p.spec.keyframes.iter().peekable();
    let mut incoming = 0.;
    while let Some((&t, a)) = iter.next() {
        let Some(&(&next, b)) = iter.peek() else {
            if rates {
                keys.push((t, vec![incoming]));
            }
            break;
        };
        let hold_out = a.interp_out == Interpolation::Hold;
        let hold = hold_out || b.interp_in == Interpolation::Hold;
        if rates {
            if !keys.is_empty() {
                arriving.push((t, vec![incoming]));
            }
            let outgoing = if hold { 0. } else { speed(a, b, 0.) };
            keys.push((t, vec![outgoing]));
            incoming = if hold { 0. } else { speed(a, b, 1.) };
            if hold {
                continue;
            }
        }
        let x0 = axis.x(p.comp(t));
        let x1 = axis.x(p.comp(next));
        if x0.max(x1) < area.left() || x0.min(x1) > area.right() || x0 == x1 {
            continue;
        }
        let pts = if hold {
            let at = if hold_out { x1 } else { x0 };
            vec![(x0, 0.), (at, 0.), (at, 1.), (x1, 1.)]
        } else {
            let lo = x0.clamp(area.left(), area.right());
            let hi = x1.clamp(area.left(), area.right());
            let steps = (((hi - lo).abs() / 2.).ceil() as usize).clamp(1, 1024);
            (0..=steps)
                .map(|i| {
                    let x = if i == steps {
                        hi
                    } else {
                        lo + (hi - lo) * i as f32 / steps as f32
                    };
                    let u = f64::from((x - x0) / (x1 - x0)).clamp(0., 1.);
                    let y = if rates {
                        speed(a, b, u)
                    } else {
                        bae_anim::progress(a, b, 1., u)
                    };
                    (x, y)
                })
                .collect()
        };
        pieces.push(Piece { dim: 0, pts });
    }
    let mut data = Sampled::new(pieces, keys);
    data.arriving = arriving;
    data
}
