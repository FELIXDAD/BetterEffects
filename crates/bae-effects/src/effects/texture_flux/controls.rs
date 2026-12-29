//! Where an installed Sapphire `S_TextureFlux` has its controls, matched by name
//! and group, and whether BAE's GPU shader draws an effect with what they are set to.

use bae_model::effect::OWN_LAYER;
use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of `S_TextureFlux` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Frequency,
    FrequencyRelX,
    Octaves,
    Seed,
    ShiftXy,
    BubbleAmount,
    BubbleSmooth,
    RotateWarpDir,
    MorphSpeed,
    MorphX,
    MorphY,
    Brightness1,
    Color1,
    Color0,
    Offset0,
    BgBrightness,
    Combine,
    InputOpacity,
    OutputOpacity,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Point,
    Color,
    Menu(&'static [(&'static str, i64)]),
}

use Kind::{Color, Menu, Number, Point};

const CONTROLS: &[(Control, &str, Kind)] = &[
    (Control::Frequency, "Frequency", Number),
    (Control::FrequencyRelX, "Frequency Rel X", Number),
    (Control::Octaves, "Octaves", Number),
    (Control::Seed, "Seed", Number),
    (Control::ShiftXy, "Shift XY", Point),
    (Control::BubbleAmount, "Bubble Amount", Number),
    (Control::BubbleSmooth, "Bubble Smooth", Number),
    (Control::RotateWarpDir, "Rotate Warp Dir", Number),
    (Control::MorphSpeed, "Morph Speed", Number),
    (Control::MorphX, "Morph X", Number),
    (Control::MorphY, "Morph Y", Number),
    (Control::Brightness1, "Brightness1", Number),
    (Control::Color1, "Color1", Color),
    (Control::Color0, "Color0", Color),
    (Control::Offset0, "Offset0", Number),
    (Control::BgBrightness, "Bg Brightness", Number),
    (
        Control::Combine,
        "Combine",
        Menu(&[
            ("Texture Only", 1),
            ("Mult", 2),
            ("Add", 3),
            ("Screen", 4),
            ("Difference", 5),
            ("Overlay", 6),
        ]),
    ),
    (
        Control::InputOpacity,
        "Input Opacity",
        Menu(&[("Normal", 2)]),
    ),
    (
        Control::OutputOpacity,
        "Output Opacity",
        Menu(&[("All Opaque", 1), ("Copy From Input", 2)]),
    ),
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
    /// Must remain false / zero (e.g. `Show Mocha Only`, `Filter`).
    Off,
    /// Unknown parameter: must remain at its default.
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
    numbers: Vec<Option<i64>>,
}

/// The mapped controls of one installed `S_TextureFlux` version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter ids whose keyframes and expressions must be checked before aliasing.
    /// Color parameters (`Color0`, `Color1`) are never included here so expression-driven
    /// color bindings render on the GPU.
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
    /// Maps the controls of `plugin`; `None` if it does not look like `S_TextureFlux`.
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
                // Only `Show Mocha Only` affects rendering when Mocha spline data is empty.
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
            if p.name == "Filter" && p.kind == ParamKind::Checkbox {
                decide.push((p.id, Decides::Off));
                continue;
            }
            if NO_MATTER_TOP.contains(&p.name.as_str()) {
                continue;
            }

            let known = CONTROLS.iter().find(|(control, name, kind)| {
                *name == p.name
                    && found.iter().all(|f| f.control != *control)
                    && matches!(
                        (kind, &p.kind),
                        (Number, ParamKind::Slider { .. } | ParamKind::Angle)
                            | (Point, ParamKind::Point)
                            | (Color, ParamKind::Color)
                            | (Menu(_), ParamKind::Popup { .. })
                    )
            });
            let mut numbers = Vec::new();
            match (known, &p.kind) {
                (Some((_, _, Menu(texts))), ParamKind::Popup { options }) => {
                    let here = |text: &String| texts.iter().find(|(t, _)| t == text).map(|t| t.1);
                    numbers = options.iter().map(here).collect();
                    let drawn = numbers.iter().map(Option::is_some).collect();
                    decide.push((p.id, Decides::Menu(drawn)));
                }
                (Some((_, _, Number | Point | Color)), _) => {}
                _ => decide.push((p.id, Decides::Stays(p.default.clone()))),
            }
            if let Some((control, ..)) = known {
                found.push(Found {
                    control: *control,
                    id: p.id,
                    default: p.default.clone(),
                    numbers,
                });
            }
        }

        let has = |c| found.iter().any(|f| f.control == c);
        (has(Control::Frequency)
            && has(Control::BubbleAmount)
            && has(Control::BubbleSmooth)
            && has(Control::MorphSpeed)
            && has(Control::Combine))
        .then(|| {
            let mut deciding: Vec<u32> = decide.iter().map(|d| d.0).collect();
            if let Some(bg) = found.iter().find(|f| f.control == Control::BgBrightness)
                && !deciding.contains(&bg.id)
            {
                deciding.push(bg.id);
            }
            Self {
                deciding,
                found,
                decide,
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

    pub fn choice<'a>(
        &'a self,
        control: Control,
        value: impl Fn(u32) -> Option<&'a Value>,
    ) -> Option<i64> {
        let numbers = &self.place(control)?.numbers;
        *numbers.get(chosen(self.value(control, value)?)?)?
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
                _ => true,
            },
            Decides::EmptyMocha(default) => is_empty_mocha(value, default.as_ref()),
            Decides::Off => as_number(value).is_some_and(|v| v.abs() < 1e-6),
            Decides::Stays(default) => {
                let default = default.as_ref();
                match (as_number(value), default.and_then(as_number)) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    _ => default == Some(value),
                }
            }
        }
    }

    /// Whether BAE draws an effect with `values` across all keyframes and expressions.
    pub fn draws(&self, values: &[(u32, Value)], keys: &[ParameterKeys]) -> bool {
        let is_decided = |id: u32| self.decide.iter().any(|d| d.0 == id);
        let base_ok = values.iter().all(|(id, value)| self.drawn(*id, value))
            && keys.iter().all(|k| {
                if !is_decided(k.id) {
                    return true;
                }
                let mut then = k.keys.iter().map(|key| &key.keyframe.value);
                k.expression.is_none() && then.all(|value| self.drawn(k.id, value))
            });
        if !base_ok {
            return false;
        }
        // `Bg Brightness` only affects modes that blend with the source background.
        // Fall back when `Combine != Texture Only` and `Bg Brightness` leaves 1.0 (uncalibrated).
        let value = |id| values.iter().find(|(k, _)| *k == id).map(|(_, v)| v);
        let uses_bg = self.choice(Control::Combine, value) != Some(1)
            || self.place(Control::Combine).is_some_and(|c| {
                keys.iter().any(|k| {
                    k.id == c.id
                        && (k.expression.is_some()
                            || k.keys.iter().any(|kf| {
                                chosen(&kf.keyframe.value)
                                    .and_then(|n| c.numbers.get(n))
                                    .copied()
                                    .flatten()
                                    != Some(1)
                            }))
                })
            });
        if uses_bg && let Some(bg) = self.place(Control::BgBrightness) {
            let is_one = |v: &Value| as_number(v).is_some_and(|n| (n - 1.0).abs() < 1e-6);
            let now_one = value(bg.id).or(bg.default.as_ref()).is_none_or(is_one);
            let keys_one = keys.iter().filter(|k| k.id == bg.id).all(|k| {
                k.expression.is_none() && k.keys.iter().all(|kf| is_one(&kf.keyframe.value))
            });
            if !now_one || !keys_one {
                return false;
            }
        }
        true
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

    fn slider(id: u32, name: &str, value: f64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: -32767.0,
                valid_max: 32767.0,
                slider_min: 0.0,
                slider_max: 100.0,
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

    pub fn texture_flux_plugin() -> EffectDef {
        EffectDef {
            match_name: "S_TextureFlux".into(),
            name: "S_TextureFlux".into(),
            category: "Sapphire Render".into(),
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
                slider(521, "Blur Mocha", 0.0),
                slider(522, "Mocha Opacity", 1.0),
                checkbox(523, "Invert Mocha", false),
                slider(524, "Resize Mocha", 1.0),
                slider(525, "Resize Rel X", 1.0),
                slider(526, "Resize Rel Y", 1.0),
                slider(527, "Shift Mocha X", 0.0),
                slider(528, "Shift Mocha Y", 0.0),
                slider(543, "Dilate Mocha", 0.0),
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
                slider(50, "Frequency", 4.0),
                slider(51, "Frequency Rel X", 1.0),
                slider(52, "Octaves", 2.0),
                slider(53, "Seed", 0.234),
                param(54, "Shift XY", ParamKind::Point, None),
                slider(55, "Bubble Amount", 1.0),
                slider(56, "Bubble Smooth", 60.0),
                slider(57, "Rotate Warp Dir", 0.0),
                slider(58, "Morph Speed", 0.3),
                slider(59, "Morph X", 0.0),
                slider(60, "Morph Y", 1.0),
                slider(61, "Brightness1", 1.0),
                param(62, "Color1", ParamKind::Color, Some(Value::Color([1.0; 4]))),
                param(
                    63,
                    "Color0",
                    ParamKind::Color,
                    Some(Value::Color([0.0, 30.0 / 255.0, 38.0 / 255.0, 1.0])),
                ),
                slider(64, "Offset0", 0.0),
                checkbox(65, "Filter", false),
                slider(66, "Bg Brightness", 1.0),
                menu(
                    67,
                    "Combine",
                    &[
                        "Texture Only",
                        "Mult",
                        "Add",
                        "Screen",
                        "Difference",
                        "Overlay",
                    ],
                    1,
                ),
                menu(
                    68,
                    "Input Opacity",
                    &["All Opaque", "Normal", "As Premult"],
                    2,
                ),
                menu(69, "Output Opacity", &["All Opaque", "Copy From Input"], 2),
                menu(540, "Mask Use", &["Luma", "Alpha"], 1),
                slider(541, "Blur Mask", 12.0),
                checkbox(542, "Invert Mask", false),
                param(249, "Help", ParamKind::Button, None),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn maps_controls_and_preserves_expression_driven_colors() {
        let def = texture_flux_plugin();
        let controls = Controls::of(&def).expect("controls");
        // Color0 (63) and Color1 (62) must never be in deciding so LSColorBinding stays on GPU.
        assert!(!controls.deciding.contains(&62));
        assert!(!controls.deciding.contains(&63));

        // Bikeriders settings + LSColorBinding expressions on Color0 & Color1 -> GPU draws.
        let bikeriders_values = [
            (50, Value::Float(2.0)),
            (51, Value::Float(2.0)),
            (56, Value::Float(500.0)),
            (58, Value::Float(0.5)),
            (63, Value::Color([0.1, 0.3, 0.9, 1.0])),
            (520, Value::Bytes(vec![0].into())),
        ];
        let color_exprs = [
            ParameterKeys {
                id: 62,
                keys: Vec::new(),
                spatial: false,
                expression: Some("// LSColorBinding".into()),
            },
            ParameterKeys {
                id: 63,
                keys: Vec::new(),
                spatial: false,
                expression: Some("// LSColorBinding".into()),
            },
        ];
        assert!(controls.draws(&bikeriders_values, &color_exprs));

        // Inactive Mocha / Mask modifiers do not trigger fallback when masks are unset.
        assert!(controls.draws(
            &[
                (521, Value::Float(10.0)),
                (541, Value::Float(30.0)),
                (542, Value::Bool(true)),
            ],
            &[]
        ));
    }

    #[test]
    fn falls_back_on_unsupported_modes_and_masks() {
        let def = texture_flux_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Mask from Layer set -> fallback.
        assert!(!controls.draws(
            &[(1, Value::PrimRef("/comp/layers/mask".parse().unwrap()))],
            &[]
        ));
        assert!(controls.draws(&[(1, Value::String(String::new()))], &[]));

        // Mask from Path set -> fallback.
        assert!(!controls.draws(
            &[(
                235,
                Value::PrimRef("/comp/layers/l1/masks/m1".parse().unwrap())
            )],
            &[]
        ));

        // Non-empty Mocha blob -> fallback; empty / single-zero -> GPU.
        assert!(controls.draws(&[(520, Value::Bytes(vec![].into()))], &[]));
        assert!(controls.draws(&[(520, Value::Bytes(vec![0].into()))], &[]));
        assert!(!controls.draws(&[(520, Value::Bytes(vec![1, 2, 3, 4].into()))], &[]));

        // Show Mocha Only = true -> fallback.
        assert!(!controls.draws(&[(529, Value::Bool(true))], &[]));

        // Filter = true -> fallback.
        assert!(!controls.draws(&[(65, Value::Bool(true))], &[]));

        // Unsupported Input Opacity -> fallback.
        assert!(!controls.draws(&[(68, Value::Int(1))], &[]));
        assert!(controls.draws(&[(68, Value::Int(2))], &[]));
        assert!(!controls.draws(&[(68, Value::Int(3))], &[]));

        // Bg Brightness != 1.0: ignored for Texture Only, falls back for Mult/Add/etc.
        assert!(controls.draws(&[(67, Value::Int(1)), (66, Value::Float(0.5))], &[]));
        assert!(!controls.draws(&[(67, Value::Int(2)), (66, Value::Float(0.5))], &[]));
        assert!(controls.draws(&[(67, Value::Int(2)), (66, Value::Float(1.0))], &[]));

        // Animated Filter keyframe -> fallback from frame 0.
        let filter_key = ParameterKeys {
            id: 65,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Bool(true)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[filter_key]));

        // Unknown non-default parameter -> fallback.
        let mut extended = def;
        extended.params.push(slider(999, "Future Knob", 0.0));
        let ext_controls = Controls::of(&extended).expect("controls");
        assert!(ext_controls.draws(&[(999, Value::Float(0.0))], &[]));
        assert!(!ext_controls.draws(&[(999, Value::Float(1.0))], &[]));
    }
}
