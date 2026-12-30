//! Where an installed Sapphire `S_HueSatBright` has its controls, matched by name
//! and group, and whether BAE's GPU shader draws an effect with what they are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale
//! `.aep` parameter IDs absent from `plugin.params` never trigger fallback.

use bae_model::effect::OWN_LAYER;
use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of `S_HueSatBright` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    HueShift,
    PreserveLuma,
    Saturation,
    Brightness,
    ScaleColors,
    OffsetDarks,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Switch,
    Color,
}

use Kind::{Color, Number, Switch};

const CONTROLS: &[(Control, &str, Kind)] = &[
    (Control::HueShift, "Hue Shift", Number),
    (Control::PreserveLuma, "Preserve Luma", Switch),
    (Control::Saturation, "Saturation", Number),
    (Control::Brightness, "Brightness", Number),
    (Control::ScaleColors, "Scale Colors", Color),
    (Control::OffsetDarks, "Offset Darks", Number),
];

/// Mask-modifier controls that have no effect while `Mask from Layer`,
/// `Mask from Path`, and `mocha` are all unset.
const NO_MATTER_TOP: &[&str] = &["Mask Use", "Blur Mask", "Invert Mask"];

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// By the text chosen: which menu indices BAE draws.
    Menu(Vec<bool>),
    /// Must remain unset (no layer reference).
    NoLayer,
    /// Must remain unset (no mask path reference).
    NoPath,
    /// Must remain empty/default Mocha blob (no splines/tracking data).
    EmptyMocha(Option<Value>),
    /// Must remain false / zero (e.g. `Show Mocha Only`).
    Off,
    /// Unknown or unsupported parameter: must remain at its default.
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
}

/// The mapped controls of one installed `S_HueSatBright` version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter IDs whose keyframes and expressions must be checked before aliasing.
    /// Primary adjustment controls (including `Scale Colors`) are never listed here so
    /// expression-driven color bindings and animated hue/sat/bright curves run on GPU.
    pub deciding: Vec<u32>,
}

fn chosen(value: &Value) -> Option<usize> {
    let number = match value {
        Value::Int(v) => *v,
        Value::Float(v) => v.round() as i64,
        _ => return None,
    };
    usize::try_from(number - 1).ok()
}

fn holds_a_value(kind: &ParamKind) -> bool {
    !matches!(
        kind,
        ParamKind::GroupStart | ParamKind::GroupEnd | ParamKind::Button | ParamKind::Display
    )
}

fn as_number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn is_empty_mocha(value: &Value, default: Option<&Value>) -> bool {
    if default == Some(value) {
        return true;
    }
    match value {
        Value::Bytes(bytes) => bytes.is_empty() || (bytes.len() == 1 && bytes[0] == 0),
        _ => false,
    }
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like `S_HueSatBright`.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        let mut found: Vec<Found> = Vec::new();
        let mut decide: Vec<(u32, Decides)> = Vec::new();
        let mut groups: Vec<&str> = Vec::new();

        for p in &plugin.params {
            match p.kind {
                ParamKind::GroupStart => {
                    groups.push(p.name.as_str());
                    continue;
                }
                ParamKind::GroupEnd => {
                    groups.pop();
                    continue;
                }
                _ => {}
            }
            if !holds_a_value(&p.kind) {
                continue;
            }
            let in_mocha = groups.contains(&"Mocha");
            if in_mocha {
                // Only `Show Mocha Only` affects output when Mocha spline data is empty.
                if p.name == "Show Mocha Only" {
                    decide.push((p.id, Decides::Off));
                }
                continue;
            }
            if p.name == "Mask from Layer" && p.kind == ParamKind::Layer {
                if p.flags.default_ref != OWN_LAYER {
                    decide.push((p.id, Decides::NoLayer));
                }
                continue;
            }
            if p.name == "Mask from Path" && p.kind == ParamKind::Path {
                decide.push((p.id, Decides::NoPath));
                continue;
            }
            if p.name == "mocha" && p.kind == ParamKind::ArbitraryData {
                decide.push((p.id, Decides::EmptyMocha(p.default.clone())));
                continue;
            }
            if NO_MATTER_TOP.contains(&p.name.as_str()) {
                continue;
            }
            // If another Sapphire version exposes an `Opacity` popup, allow only `Normal`.
            if p.name == "Opacity"
                && let ParamKind::Popup { options } = &p.kind
            {
                let drawn = options.iter().map(|opt| opt == "Normal").collect();
                decide.push((p.id, Decides::Menu(drawn)));
                continue;
            }

            let known = CONTROLS.iter().find(|(control, name, kind)| {
                *name == p.name
                    && found.iter().all(|f| f.control != *control)
                    && matches!(
                        (kind, &p.kind),
                        (Number, ParamKind::Slider { .. } | ParamKind::Angle)
                            | (Switch, ParamKind::Checkbox)
                            | (Color, ParamKind::Color)
                    )
            });
            if let Some((control, ..)) = known {
                found.push(Found {
                    control: *control,
                    id: p.id,
                    default: p.default.clone(),
                });
            } else {
                decide.push((p.id, Decides::Stays(p.default.clone())));
            }
        }

        let has = |c| found.iter().any(|f| f.control == c);
        (has(Control::HueShift)
            && has(Control::PreserveLuma)
            && has(Control::Saturation)
            && has(Control::Brightness)
            && has(Control::ScaleColors)
            && has(Control::OffsetDarks))
        .then(|| {
            let deciding = decide.iter().map(|d| d.0).collect();
            Self {
                found,
                decide,
                deciding,
            }
        })
    }

    fn place(&self, control: Control) -> Option<&Found> {
        self.found.iter().find(|f| f.control == control)
    }

    pub fn value<'a>(
        &'a self,
        control: Control,
        value: impl Fn(u32) -> Option<&'a Value>,
    ) -> Option<&'a Value> {
        let found = self.place(control)?;
        value(found.id).or(found.default.as_ref())
    }

    fn drawn(&self, id: u32, value: &Value) -> bool {
        let Some((_, decides)) = self.decide.iter().find(|d| d.0 == id) else {
            return true;
        };
        match decides {
            Decides::Menu(drawn) => chosen(value).and_then(|n| drawn.get(n)) == Some(&true),
            Decides::NoLayer | Decides::NoPath => match value {
                Value::PrimRef(_) => false,
                Value::String(path) => path.is_empty(),
                Value::Int(v) => *v == 0,
                _ => true,
            },
            Decides::EmptyMocha(default) => is_empty_mocha(value, default.as_ref()),
            Decides::Off => as_number(value).is_some_and(|v| v.abs() < 1e-6),
            Decides::Stays(default) => {
                let default = default.as_ref();
                match (as_number(value), default.and_then(as_number)) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    _ => match (value, default) {
                        (Value::Color([r1, g1, b1, _]), Some(Value::Color([r2, g2, b2, _]))) => {
                            (r1 - r2).abs() < 1e-4
                                && (g1 - g2).abs() < 1e-4
                                && (b1 - b2).abs() < 1e-4
                        }
                        _ => default == Some(value),
                    },
                }
            }
        }
    }

    /// Whether BAE draws an effect with `values` across all keyframes and expressions.
    pub fn draws(&self, values: &[(u32, Value)], keys: &[ParameterKeys]) -> bool {
        let is_decided = |id: u32| self.decide.iter().any(|d| d.0 == id);
        values.iter().all(|(id, value)| self.drawn(*id, value))
            && keys.iter().all(|k| {
                if !is_decided(k.id) {
                    return true;
                }
                let mut then = k.keys.iter().map(|key| &key.keyframe.value);
                k.expression.is_none() && then.all(|value| self.drawn(k.id, value))
            })
    }
}

#[cfg(test)]
pub(super) mod tests {
    use bae_model::{EffectParamDef, Keyframe, PluginRef};
    use bae_render::effect::ParameterKey;

    use super::*;

    fn param(id: u32, name: &str, kind: ParamKind, default: Option<Value>) -> EffectParamDef {
        EffectParamDef {
            id,
            name: name.into(),
            match_name: None,
            kind,
            default,
            flags: Default::default(),
        }
    }

    fn slider(id: u32, name: &str, value: f64, valid: [f64; 2], range: [f64; 2]) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: valid[0],
                valid_max: valid[1],
                slider_min: range[0],
                slider_max: range[1],
                precision: 3,
                integer: false,
                display: "none".into(),
            },
            Some(Value::Float(value)),
        )
    }

    fn checkbox(id: u32, name: &str, value: bool) -> EffectParamDef {
        param(id, name, ParamKind::Checkbox, Some(Value::Bool(value)))
    }

    fn menu(id: u32, name: &str, opts: &[&str], value: i64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Popup {
                options: opts.iter().map(|s| (*s).to_owned()).collect(),
            },
            Some(Value::Int(value)),
        )
    }

    pub fn s_huesatbright_plugin() -> EffectDef {
        EffectDef {
            match_name: "S_HueSatBright".into(),
            name: "S_HueSatBright".into(),
            category: "Sapphire Adjust".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(239, "Load Preset", ParamKind::Button, None),
                param(238, "Save Preset", ParamKind::Button, None),
                param(1, "Mask from Layer", ParamKind::Layer, None),
                param(235, "Mask from Path", ParamKind::Path, None),
                param(
                    520,
                    "mocha",
                    ParamKind::ArbitraryData,
                    Some(Value::Bytes(vec![0].into())),
                ),
                param(241, "Edit Mocha", ParamKind::Button, None),
                param(250, "Mocha", ParamKind::GroupStart, None),
                slider(521, "Blur Mocha", 0.0, [0.0, 32767.0], [0.0, 96.0]),
                slider(522, "Mocha Opacity", 1.0, [0.0, 1.0], [0.0, 1.0]),
                checkbox(523, "Invert Mocha", false),
                slider(524, "Resize Mocha", 1.0, [0.0, 2.0], [0.0, 2.0]),
                slider(525, "Resize Rel X", 1.0, [0.0, 2.0], [0.0, 2.0]),
                slider(526, "Resize Rel Y", 1.0, [0.0, 2.0], [0.0, 2.0]),
                slider(
                    527,
                    "Shift Mocha X",
                    0.0,
                    [-32767.0, 32767.0],
                    [-3840.0, 3840.0],
                ),
                slider(
                    528,
                    "Shift Mocha Y",
                    0.0,
                    [-32767.0, 32767.0],
                    [-3840.0, 3840.0],
                ),
                slider(543, "Dilate Mocha", 0.0, [-100.0, 100.0], [-100.0, 100.0]),
                menu(544, "Dilation Quality", &["Fast", "High"], 1),
                checkbox(531, "Bypass Mocha", false),
                checkbox(529, "Show Mocha Only", false),
                menu(
                    530,
                    "Combine Masks",
                    &["Union", "Intersect", "Mocha Only"],
                    1,
                ),
                param(251, "", ParamKind::GroupEnd, None),
                slider(50, "Hue Shift", 0.0, [-1.0, 1.0], [-1.0, 1.0]),
                checkbox(51, "Preserve Luma", false),
                slider(52, "Saturation", 1.0, [-2.0, 8.0], [0.0, 2.0]),
                slider(53, "Brightness", 1.0, [0.0, 32767.0], [0.0, 5.0]),
                param(
                    54,
                    "Scale Colors",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 1.0, 1.0, 1.0])),
                ),
                slider(55, "Offset Darks", 0.0, [-8.0, 2.0], [-5.0, 1.0]),
                menu(540, "Mask Use", &["Luma", "Alpha"], 1),
                slider(541, "Blur Mask", 12.0, [0.0, 32767.0], [0.0, 960.0]),
                checkbox(542, "Invert Mask", false),
                param(249, "Help", ParamKind::Button, None),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn maps_controls_and_allows_color_and_slider_expressions() {
        let def = s_huesatbright_plugin();
        let controls = Controls::of(&def).expect("controls");

        // None of the 6 primary controls (especially Scale Colors id=54) may be in deciding.
        for id in [50, 51, 52, 53, 54, 55] {
            assert!(
                !controls.deciding.contains(&id),
                "primary control {id} must not be in deciding"
            );
        }

        let values = [
            (50, Value::Float(0.2)),
            (51, Value::Bool(true)),
            (52, Value::Float(1.05)),
            (53, Value::Float(1.2)),
            (54, Value::Color([1.0, 0.85, 0.7, 1.0])),
            (55, Value::Float(-0.08)),
            (520, Value::Bytes(vec![0].into())),
            // Inactive Mocha / Mask modifiers do not trigger fallback when masks are unset.
            (521, Value::Float(10.0)),
            (523, Value::Bool(true)),
            (540, Value::Int(2)),
            (541, Value::Float(30.0)),
            (542, Value::Bool(true)),
            // Stale .aep ID outside plugin.params is ignored.
            (9999, Value::Int(42)),
        ];
        let exprs = [
            ParameterKeys {
                id: 54,
                keys: Vec::new(),
                spatial: false,
                expression: Some("effect(\"Color Control\")(\"Color\")".into()),
            },
            ParameterKeys {
                id: 50,
                keys: Vec::new(),
                spatial: false,
                expression: Some("time * 0.1".into()),
            },
        ];
        assert!(controls.draws(&values, &exprs));
    }

    #[test]
    fn falls_back_on_masks_mocha_unsupported_modes_and_unknown_params() {
        let def = s_huesatbright_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Mask from Layer set -> fallback; empty / zero -> GPU.
        assert!(!controls.draws(
            &[(1, Value::PrimRef("/comp/layers/mask".parse().unwrap()))],
            &[]
        ));
        assert!(controls.draws(&[(1, Value::String(String::new()))], &[]));
        assert!(controls.draws(&[(1, Value::Int(0))], &[]));
        assert!(!controls.draws(&[(1, Value::Int(2))], &[]));

        // Mask from Path set -> fallback.
        assert!(!controls.draws(
            &[(
                235,
                Value::PrimRef("/comp/layers/l1/masks/m1".parse().unwrap())
            )],
            &[]
        ));
        assert!(controls.draws(&[(235, Value::Int(0))], &[]));

        // Non-empty Mocha blob -> fallback; empty / single-zero -> GPU.
        assert!(controls.draws(&[(520, Value::Bytes(vec![].into()))], &[]));
        assert!(controls.draws(&[(520, Value::Bytes(vec![0].into()))], &[]));
        assert!(!controls.draws(&[(520, Value::Bytes(vec![1, 2, 3, 4].into()))], &[]));

        // Show Mocha Only = true -> fallback (static, keyframed, or expression).
        assert!(!controls.draws(&[(529, Value::Bool(true))], &[]));
        let mocha_only_key = ParameterKeys {
            id: 529,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Bool(true)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[mocha_only_key]));
        let mocha_only_expr = ParameterKeys {
            id: 529,
            keys: Vec::new(),
            spatial: false,
            expression: Some("1".into()),
        };
        assert!(!controls.draws(&[], &[mocha_only_expr]));

        // Extended version with Opacity, Bg Brightness, Mix with Source, or future knob.
        let mut extended = def;
        extended.params.push(menu(
            60,
            "Opacity",
            &["All Opaque", "Normal", "As Premult"],
            2,
        ));
        extended
            .params
            .push(slider(61, "Bg Brightness", 1.0, [0.0, 32767.0], [0.0, 5.0]));
        extended
            .params
            .push(slider(62, "Mix with Source", 0.0, [0.0, 1.0], [0.0, 1.0]));
        extended
            .params
            .push(slider(999, "Future Knob", 0.0, [0.0, 10.0], [0.0, 10.0]));
        let ext = Controls::of(&extended).expect("extended controls");
        assert!(ext.draws(
            &[
                (60, Value::Int(2)),
                (61, Value::Float(1.0)),
                (62, Value::Float(0.0)),
                (999, Value::Float(0.0)),
            ],
            &[]
        ));
        assert!(!ext.draws(&[(60, Value::Int(1))], &[]));
        assert!(!ext.draws(&[(60, Value::Int(3))], &[]));
        assert!(!ext.draws(&[(61, Value::Float(0.5))], &[]));
        assert!(!ext.draws(&[(62, Value::Float(0.5))], &[]));
        assert!(!ext.draws(&[(999, Value::Float(1.0))], &[]));
    }
}
