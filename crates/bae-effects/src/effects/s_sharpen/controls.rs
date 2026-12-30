//! Where an installed Sapphire `S_Sharpen` has its controls, matched by name
//! and group, and whether BAE's GPU shader draws an effect with what they are
//! set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected;
//! stale `.aep` parameter IDs absent from `plugin.params` never trigger
//! fallback.

use bae_model::effect::OWN_LAYER;
use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// Canonical `Quality` choice values returned by [`Controls::choice`].
pub(super) const QUALITY_BEST: i64 = 1;
pub(super) const QUALITY_FAST: i64 = 2;

/// Canonical `Opacity` choice values returned by [`Controls::choice`].
const OPACITY_ALL_OPAQUE: i64 = 1;
pub(super) const OPACITY_NORMAL: i64 = 2;
const OPACITY_AS_PREMULT: i64 = 3;

/// A control of `S_Sharpen` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Quality,
    SharpenAmp,
    EdgeThreshold,
    SmallDetailSize,
    ScaleTiny,
    ScaleSmall,
    ScaleMedium,
    ScaleLarge,
    SharpenWidth,
    SharpenLuma,
    SharpenChroma,
    SharpenRed,
    SharpenGreen,
    SharpenBlue,
    Opacity,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Menu(&'static [(&'static str, i64)]),
}

use Kind::{Menu, Number};

/// `(control, group, name, kind)` — group `""` matches top-level controls.
const CONTROLS: &[(Control, &str, &str, Kind)] = &[
    (
        Control::Quality,
        "",
        "Quality",
        Menu(&[("Best", QUALITY_BEST), ("Fast", QUALITY_FAST)]),
    ),
    (Control::SharpenAmp, "", "Sharpen Amp", Number),
    (Control::EdgeThreshold, "", "Edge Threshold", Number),
    (Control::SmallDetailSize, "", "Small Detail Size", Number),
    (
        Control::ScaleTiny,
        "Detail Levels",
        "Scale Tiny Details",
        Number,
    ),
    (
        Control::ScaleSmall,
        "Detail Levels",
        "Scale Small Details",
        Number,
    ),
    (
        Control::ScaleMedium,
        "Detail Levels",
        "Scale Medium Details",
        Number,
    ),
    (
        Control::ScaleLarge,
        "Detail Levels",
        "Scale Large Details",
        Number,
    ),
    (Control::SharpenWidth, "", "Sharpen Width", Number),
    (Control::SharpenLuma, "", "Sharpen Luma", Number),
    (Control::SharpenChroma, "", "Sharpen Chroma", Number),
    (Control::SharpenRed, "", "Sharpen Red", Number),
    (Control::SharpenGreen, "", "Sharpen Green", Number),
    (Control::SharpenBlue, "", "Sharpen Blue", Number),
    (
        Control::Opacity,
        "",
        "Opacity",
        Menu(&[
            ("All Opaque", OPACITY_ALL_OPAQUE),
            ("Normal", OPACITY_NORMAL),
            ("As Premult", OPACITY_AS_PREMULT),
        ]),
    ),
];

/// Top-level controls that do not affect the rendered pixels while no matte or
/// Mocha mask is active (`Show Small Detail Size` is a UI-only overlay toggle;
/// mask modifiers are inactive when no mask source is attached).
const NO_MATTER_TOP: &[&str] = &[
    "Show Small Detail Size",
    "Mask Use",
    "Blur Mask",
    "Invert Mask",
];

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// Allowed 1-based menu indices (by choice label).
    Menu(Vec<bool>),
    /// Must remain unset (no layer reference).
    NoLayer,
    /// Must remain unset (no mask path reference).
    NoPath,
    /// Must remain empty/default Mocha blob (no splines/tracking data).
    EmptyMocha(Option<Value>),
    /// Must remain false / zero (e.g. `Show Mocha Only`).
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

/// The mapped controls of one installed `S_Sharpen` version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter IDs whose keyframes and expressions must be checked before
    /// aliasing. Numeric sharpening parameters are never included here so
    /// keyframed and expression-driven sharpening renders on the GPU.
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
    /// Maps the controls of `plugin`; `None` if it does not look like `S_Sharpen`.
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

            let group = groups.last().copied().unwrap_or("");
            if groups.contains(&"Mocha") {
                if p.name == "Show Mocha Only" {
                    decide.push((p.id, Decides::Off));
                }
                continue;
            }

            if (p.name == "Matte from Layer" || p.name == "Mask from Layer")
                && p.kind == ParamKind::Layer
            {
                if p.flags.default_ref != OWN_LAYER {
                    decide.push((p.id, Decides::NoLayer));
                }
                continue;
            }
            if (p.name == "Matte from Path" || p.name == "Mask from Path")
                && p.kind == ParamKind::Path
            {
                decide.push((p.id, Decides::NoPath));
                continue;
            }
            if p.name == "mocha" && p.kind == ParamKind::ArbitraryData {
                decide.push((p.id, Decides::EmptyMocha(p.default.clone())));
                continue;
            }
            if group.is_empty() && NO_MATTER_TOP.contains(&p.name.as_str()) {
                continue;
            }

            let known = CONTROLS.iter().find(|(control, want_group, name, kind)| {
                *want_group == group
                    && *name == p.name
                    && found.iter().all(|f| f.control != *control)
                    && matches!(
                        (kind, &p.kind),
                        (Number, ParamKind::Slider { .. } | ParamKind::Angle)
                            | (Menu(_), ParamKind::Popup { .. })
                    )
            });

            let mut numbers = Vec::new();
            match (known, &p.kind) {
                (Some((_, _, _, Menu(texts))), ParamKind::Popup { options }) => {
                    let here = |text: &String| texts.iter().find(|(t, _)| t == text).map(|t| t.1);
                    numbers = options.iter().map(here).collect();
                    let drawn: Vec<bool> = numbers.iter().map(Option::is_some).collect();
                    // Only add menu to `decide` if some option is unsupported; when every
                    // option is supported, even expressions on the popup stay on the GPU.
                    if drawn.iter().any(|&ok| !ok) {
                        decide.push((p.id, Decides::Menu(drawn)));
                    }
                }
                (Some((_, _, _, Number)), _) => {}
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
        (has(Control::Quality)
            && has(Control::SharpenAmp)
            && has(Control::EdgeThreshold)
            && has(Control::SmallDetailSize)
            && has(Control::ScaleTiny)
            && has(Control::ScaleSmall)
            && has(Control::ScaleMedium)
            && has(Control::ScaleLarge)
            && has(Control::SharpenWidth)
            && has(Control::Opacity))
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
                Value::Int(v) => *v == 0,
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

    pub fn s_sharpen_plugin() -> EffectDef {
        EffectDef {
            match_name: "S_Sharpen".into(),
            name: "S_Sharpen".into(),
            category: "Sapphire Blur+Sharpen".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(239, "Load Preset", ParamKind::Button, None),
                param(238, "Save Preset", ParamKind::Button, None),
                param(2, "Matte from Layer", ParamKind::Layer, None),
                param(235, "Matte from Path", ParamKind::Path, None),
                menu(1, "Quality", &["Best", "Fast"], 1),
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
                slider(50, "Sharpen Amp", 1.0),
                slider(105, "Edge Threshold", 0.15),
                slider(106, "Small Detail Size", 2.4),
                param(252, "Detail Levels", ParamKind::GroupStart, None),
                slider(107, "Scale Tiny Details", 3.0),
                slider(108, "Scale Small Details", 1.5),
                slider(109, "Scale Medium Details", 1.0),
                slider(110, "Scale Large Details", 2.0),
                param(253, "", ParamKind::GroupEnd, None),
                slider(51, "Sharpen Width", 26.88),
                slider(100, "Sharpen Luma", 1.0),
                slider(101, "Sharpen Chroma", 1.0),
                slider(102, "Sharpen Red", 1.0),
                slider(103, "Sharpen Green", 1.0),
                slider(104, "Sharpen Blue", 1.0),
                menu(52, "Opacity", &["All Opaque", "Normal", "As Premult"], 2),
                menu(540, "Mask Use", &["Luma", "Alpha"], 1),
                slider(541, "Blur Mask", 12.0),
                checkbox(542, "Invert Mask", false),
                checkbox(200, "Show Small Detail Size", true),
                param(249, "Help", ParamKind::Button, None),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn accepts_active_controls_animations_and_inactive_subcontrols() {
        let def = s_sharpen_plugin();
        let controls = Controls::of(&def).expect("controls");

        // None of the sharpening parameters belong in `deciding`.
        for id in [
            1, 50, 51, 52, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 200,
        ] {
            assert!(
                !controls.deciding.contains(&id),
                "id {id} should not decide"
            );
        }

        let values = vec![
            (1, Value::Int(1)),
            (50, Value::Float(0.25)),
            (51, Value::Float(26.88)),
            (52, Value::Int(2)),
            (100, Value::Float(1.19)),
            (101, Value::Float(1.24)),
            (102, Value::Float(1.18)),
            (103, Value::Float(1.15)),
            (104, Value::Float(1.21)),
            (105, Value::Float(0.14)),
            (106, Value::Float(6.0)),
            (107, Value::Float(1.78)),
            (108, Value::Float(2.06)),
            (109, Value::Float(1.63)),
            (110, Value::Float(1.67)),
            (200, Value::Bool(true)),
            (520, Value::Bytes(vec![0].into())),
            // Inactive Mocha & mask modifiers when no mask is attached:
            (521, Value::Float(8.0)),
            (541, Value::Float(25.0)),
            (542, Value::Bool(true)),
            // Stale ID absent from plugin.params:
            (999, Value::Int(42)),
        ];
        let animated_amp = [ParameterKeys {
            id: 50,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Float(1.5)),
            }],
            spatial: false,
            expression: Some("time * 0.5".into()),
        }];
        assert!(controls.draws(&values, &animated_amp));
        assert!(controls.draws(&[(1, Value::Int(2))], &[]));
        assert!(controls.draws(&[(52, Value::Int(1))], &[]));
        assert!(controls.draws(&[(52, Value::Int(3))], &[]));
        assert!(controls.draws(&[(200, Value::Bool(false))], &[]));
    }

    #[test]
    fn falls_back_on_masks_mocha_unsupported_choices_and_unknown_params() {
        let def = s_sharpen_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Matte from Layer set -> fallback.
        assert!(!controls.draws(
            &[(2, Value::PrimRef("/comp/layers/mask".parse().unwrap()))],
            &[]
        ));
        assert!(controls.draws(&[(2, Value::String(String::new()))], &[]));
        assert!(controls.draws(&[(2, Value::Int(0))], &[]));
        assert!(!controls.draws(&[(2, Value::Int(2))], &[]));

        // Matte from Path set -> fallback.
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
        assert!(!controls.draws(&[(520, Value::Bytes(vec![1, 2, 3].into()))], &[]));

        // Show Mocha Only = true -> fallback.
        assert!(!controls.draws(&[(529, Value::Bool(true))], &[]));

        // Keyframe on Show Mocha Only -> fallback from frame 0.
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

        // Expression on Show Mocha Only -> fallback.
        let mocha_only_expr = ParameterKeys {
            id: 529,
            keys: Vec::new(),
            spatial: false,
            expression: Some("1".into()),
        };
        assert!(!controls.draws(&[], &[mocha_only_expr]));

        // Mask from Layer/Path naming variant also falls back.
        let mut alt_names = def.clone();
        for p in &mut alt_names.params {
            if p.name == "Matte from Layer" {
                p.name = "Mask from Layer".into();
            } else if p.name == "Matte from Path" {
                p.name = "Mask from Path".into();
            }
        }
        let alt_controls = Controls::of(&alt_names).expect("alt controls");
        assert!(!alt_controls.draws(&[(2, Value::Int(1))], &[]));
        assert!(!alt_controls.draws(
            &[(
                235,
                Value::PrimRef("/comp/layers/l1/masks/m1".parse().unwrap())
            )],
            &[]
        ));

        // Unrecognized Quality / Opacity mode in a future version falls back.
        let mut extra_menu = def.clone();
        if let Some(p) = extra_menu.params.iter_mut().find(|p| p.id == 1) {
            p.kind = ParamKind::Popup {
                options: vec!["Best".into(), "Fast".into(), "Ultra".into()],
            };
        }
        if let Some(p) = extra_menu.params.iter_mut().find(|p| p.id == 52) {
            p.kind = ParamKind::Popup {
                options: vec![
                    "All Opaque".into(),
                    "Normal".into(),
                    "As Premult".into(),
                    "Custom".into(),
                ],
            };
        }
        let extra_controls = Controls::of(&extra_menu).expect("extra menu");
        assert!(extra_controls.draws(&[(1, Value::Int(1)), (52, Value::Int(2))], &[]));
        assert!(!extra_controls.draws(&[(1, Value::Int(3))], &[]));
        assert!(!extra_controls.draws(&[(52, Value::Int(4))], &[]));

        // Unknown non-default param -> fallback.
        let mut extended = def;
        extended.params.push(slider(900, "Future Knob", 0.0));
        let ext_controls = Controls::of(&extended).expect("extended controls");
        assert!(ext_controls.draws(&[(900, Value::Float(0.0))], &[]));
        assert!(!ext_controls.draws(&[(900, Value::Float(1.0))], &[]));
    }
}
