//! A separated 2D Position has two independent temporal curves. The squares
//! are their union, but each dot is evaluated on the original curves.
use super::*;
use bae_model::{Keyframe, Stage, Value};
use bae_motion::ValueEdit;

const X: &str = bae_motion::dimensions::COMPONENTS[0];
const Y: &str = bae_motion::dimensions::COMPONENTS[1];
pub(super) const NAMES: [&str; 2] = [X, Y];

struct Axis {
    curve: Option<Curve>,
    constant: f64,
    keys: std::collections::BTreeSet<Time>,
}

impl Axis {
    fn sample(&self, time: Time) -> f64 {
        self.curve
            .as_ref()
            .and_then(|c| c.sample(time).as_f64())
            .unwrap_or(self.constant)
    }
}

pub(super) struct Axes([Axis; 2]);

impl Axes {
    pub(super) fn read(
        stage: &Stage,
        layer: &PrimPath,
        overrides: &[AttrOverride],
        edits: &[KeyEdit],
    ) -> (AttrSpec, Box<Self>) {
        let changes = if edits.first().is_some_and(|e| e.key.path == *layer) {
            bae_motion::keys::specs_with_edits(stage, values(edits), false)
        } else {
            Vec::new()
        };
        let axes = Self(NAMES.map(|attr| {
            let spec = changes
                .iter()
                .find(|(p, a, _)| p == layer && a == attr)
                .map(|(_, _, s)| s)
                .or_else(|| live_spec(stage, overrides, layer, attr));
            Axis {
                curve: spec.and_then(|s| Curve::new(&s.keyframes, CurveKind::PerDimension)),
                constant: spec
                    .and_then(|s| s.value.as_ref())
                    .and_then(Value::as_f64)
                    .unwrap_or_default(),
                keys: spec
                    .into_iter()
                    .flat_map(|s| s.keyframes.keys().copied())
                    .collect(),
            }
        }));
        let mut path = AttrSpec::default();
        for &t in axes.0[0].keys.union(&axes.0[1].keys) {
            path.keyframes
                .insert(t, Keyframe::linear(Value::Vec3(axes.point(t).to_array())));
        }
        (path, Box::new(axes))
    }

    pub(super) fn point(&self, time: Time) -> DVec3 {
        DVec3::new(self.0[0].sample(time), self.0[1].sample(time), 0.)
    }

    pub(super) fn keys(&self, layer: &PrimPath, time: Time) -> Vec<KeyRef> {
        NAMES
            .iter()
            .enumerate()
            .filter(|(i, _)| self.0[*i].keys.contains(&time))
            .map(|(_, a)| KeyRef::new(layer.clone(), *a, time))
            .collect()
    }

    pub(super) fn start(&self, session: &SharedSession, key: KeyRef, origin: Pos2) -> PathDrag {
        let mut s = session.lock();
        let same = |k: &&KeyRef| k.path == key.path && NAMES.contains(&k.attr.as_str());
        // A point that wasn't selected moves by itself. A selected group
        // translates every existing scalar key, including unpaired keys.
        let mut moving = if s.selected_keys.contains(&key) {
            s.selected_keys
                .iter()
                .filter(same)
                .cloned()
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if !moving.iter().any(|k| k.time != key.time) {
            moving = NAMES
                .map(|a| KeyRef::new(key.path.clone(), a, key.time))
                .to_vec();
        }
        s.selected_props = NAMES.map(|a| (key.path.clone(), a.to_owned())).to_vec();
        s.selected_keys = moving
            .iter()
            .filter(|k| self.0[usize::from(k.attr == Y)].curve.is_some())
            .cloned()
            .collect();
        moving.retain(|k| k != &key);
        PathDrag::Key {
            key,
            origin,
            others: moving,
        }
    }

    pub(super) fn edits(&self, key: &KeyRef, others: &[KeyRef], delta: DVec3) -> Vec<KeyEdit> {
        std::iter::once(key)
            .chain(others)
            .map(|k| {
                let i = usize::from(k.attr == Y);
                let mut edit = KeyEdit::new(k.clone());
                edit.value = Some(Value::Float(self.0[i].sample(k.time) + delta[i]));
                edit
            })
            .collect()
    }
}

pub(super) fn values(edits: &[KeyEdit]) -> Vec<ValueEdit> {
    edits
        .iter()
        .filter(|e| NAMES.contains(&e.key.attr.as_str()))
        .filter_map(|e| {
            Some(ValueEdit {
                path: e.key.path.clone(),
                attr: e.key.attr.clone(),
                time: e.key.time,
                value: e.value.clone()?,
            })
        })
        .collect()
}
