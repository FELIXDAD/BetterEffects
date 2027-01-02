//! The graph supplies the current value, evaluated key curves and any expression
//! samples previously requested by this effect, in layer seconds.
use super::*;
use bae_aex_host::ipc::ParamKeys;
use bae_anim::{Curve, CurveKind};
use std::sync::Mutex;

pub(super) struct Track {
    pub(super) times: Vec<f64>,
    rate: f64,
    scale: f64,
    kind: ParamKind,
    curve: Option<Curve>,
    held: Vec<ParamValue>,
    expression: Option<Vec<(f64, ParamValue)>>,
    pub(super) asked: Mutex<Vec<f64>>,
}

impl Track {
    pub(super) fn new(q: &ParamKeys, rate: f64, kind: ParamKind) -> Self {
        let curve = q.curve.as_ref().and_then(|c| {
            let mode = if c.spatial {
                CurveKind::Spatial
            } else {
                CurveKind::PerDimension
            };
            let mut curve = Curve::new(&c.keys.iter().cloned().collect(), mode)?;
            if let ParamKind::IntSlider { .. } = kind {
                curve = curve.counting();
            }
            let range = match &kind {
                ParamKind::IntSlider { valid: (a, b), .. } => Some((f64::from(*a), f64::from(*b))),
                ParamKind::FloatSlider { valid, .. } => Some(*valid),
                _ => None,
            };
            if let Some((lo, hi)) = range
                && lo <= hi
            {
                curve = curve.with_clamp(lo, hi);
            }
            Some(curve)
        });
        let held = if curve.is_none() && q.expression.is_none() {
            q.keys.iter().map(|k| k.value.clone()).collect()
        } else {
            vec![]
        };
        Self {
            times: q.keys.iter().map(|k| k.time * rate).collect(),
            rate,
            scale: q.curve.as_ref().map_or(1., |c| c.s),
            kind,
            curve,
            held,
            expression: q.expression.as_ref().map(|_| q.samples.clone()),
            asked: Mutex::default(),
        }
    }

    fn at(&self, frame: f64) -> Option<ParamValue> {
        let seconds = frame / self.rate;
        if let Some(samples) = &self.expression {
            if let Some((_, v)) = samples.iter().find(|(t, _)| (*t - seconds).abs() < 1e-6) {
                return Some(v.clone());
            }
            let mut asked = self.asked.lock().ok()?;
            if asked.len() < 256 && !asked.iter().any(|t| (*t - seconds).abs() < 1e-6) {
                asked.push(seconds);
            }
            return None;
        }
        let Some(curve) = &self.curve else {
            // Discrete controls can have keys without a numeric interpolation curve.
            let index = self
                .times
                .partition_point(|t| *t <= frame)
                .saturating_sub(1);
            return self.held.get(index).cloned();
        };
        let value = curve.sample(bae_model::Time::from_seconds(seconds));
        ParamValue::of(&self.kind, &value, self.scale)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn ofx_track_value(
    track: *const Track,
    frame: f64,
    numbers: *mut [f64; 4],
) -> i32 {
    if !frame.is_finite() || track.is_null() || numbers.is_null() {
        return 0;
    }
    // SAFETY: Module retains the immutable track through the last action on the
    // instance. The caller supplies four writable doubles for this query only.
    let (track, numbers) = unsafe { (&*track, &mut *numbers) };
    let Some(value) = track.at(frame) else {
        return 0;
    };
    match value {
        ParamValue::Bool(b) => numbers[0] = f64::from(b),
        ParamValue::Int(i) => numbers[0] = f64::from(i),
        ParamValue::Float(f) => numbers[0] = f,
        ParamValue::Choice(i) => numbers[0] = f64::from(i),
        ParamValue::Point(p) => numbers[..2].copy_from_slice(&p),
        ParamValue::Point3(p) => numbers[..3].copy_from_slice(&p),
        ParamValue::Color(c) => *numbers = c,
        _ => return 0,
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use bae_aex_host::ipc::ParamKey;

    #[test]
    fn held_controls_and_subframe_expression_requests_use_layer_seconds() {
        let kind = ParamKind::Checkbox {
            default: false,
            label: String::new(),
        };
        let mut keys = ParamKeys {
            param: 0,
            keys: [(0., false), (0.25, true)]
                .map(|(time, value)| ParamKey {
                    time,
                    value: ParamValue::Bool(value),
                    hold: true,
                })
                .to_vec(),
            expression: None,
            samples: vec![],
            curve: None,
        };
        let track = Track::new(&keys, 24., kind.clone());
        assert_eq!(track.at(-1.), Some(ParamValue::Bool(false)));
        assert_eq!(track.at(5.75), Some(ParamValue::Bool(false)));
        assert_eq!(track.at(6.), Some(ParamValue::Bool(true)));
        keys.expression = Some("time > 0.1".into());
        keys.samples.push((0.125, ParamValue::Bool(true)));
        let track = Track::new(&keys, 24., kind);
        assert_eq!(track.at(3.), Some(ParamValue::Bool(true)));
        assert_eq!(track.at(1.5), None);
        assert_eq!(track.at(1.5), None);
        assert_eq!(*track.asked.lock().unwrap(), [0.0625]);
    }
}
