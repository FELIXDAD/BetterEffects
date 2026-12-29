//! Where an installed BCC+ Magic Sharp has the controls of the sharpening passes,
//! found by name and group, and whether BAE draws an effect with what they are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale
//! `.aep` parameter IDs absent from `plugin.params` (such as legacy FX-Editor IDs
//! serialized by older Continuum versions) never trigger fallback.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of BCC+ Magic Sharp that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    SharpenAmount,
    SharpenThreshold,
    SharpenRadius,
    EdgeSensitivity,
    FinePass,
    FineSharpen,
    SmallPass,
    SmallSharpen,
    MediumPass,
    MediumSharpen,
    CoarsePass,
    CoarseSharpen,
    Luma,
    Chroma,
    Red,
    Green,
    Blue,
    RangeOn,
    HighlightThreshold,
    MidtoneHighThreshold,
    MidtoneLowThreshold,
    ShadowThreshold,
    Highlight,
    Midtone,
    Shadow,
    MixWithOriginal,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Switch,
}

use Kind::{Number, Switch};

/// `(control, group, name, kind)` — group `""` matches top-level controls.
const CONTROLS: &[(Control, &str, &str, Kind)] = &[
    (Control::SharpenAmount, "", "Sharpen Amount", Number),
    (Control::SharpenThreshold, "", "Sharpen Threshold", Number),
    (Control::SharpenRadius, "", "Sharpen Radius", Number),
    (Control::EdgeSensitivity, "", "Edge Sensitivity", Number),
    (Control::FinePass, "Detail Tuning", "Fine Pass", Switch),
    (
        Control::FineSharpen,
        "Detail Tuning",
        "Fine Sharpen",
        Number,
    ),
    (Control::SmallPass, "Detail Tuning", "Small Pass", Switch),
    (
        Control::SmallSharpen,
        "Detail Tuning",
        "Small Sharpen",
        Number,
    ),
    (Control::MediumPass, "Detail Tuning", "Medium Pass", Switch),
    (
        Control::MediumSharpen,
        "Detail Tuning",
        "Medium Sharpen",
        Number,
    ),
    (Control::CoarsePass, "Detail Tuning", "Coarse Pass", Switch),
    (
        Control::CoarseSharpen,
        "Detail Tuning",
        "Coarse Sharpen",
        Number,
    ),
    (Control::Luma, "Channel Tuning", "Luma", Number),
    (Control::Chroma, "Channel Tuning", "Chroma", Number),
    (Control::Red, "Channel Tuning", "Red", Number),
    (Control::Green, "Channel Tuning", "Green", Number),
    (Control::Blue, "Channel Tuning", "Blue", Number),
    (
        Control::RangeOn,
        "Range Tuning",
        "High, Mid, Shadow On",
        Switch,
    ),
    (
        Control::HighlightThreshold,
        "Range Tuning",
        "Highlight Threshold",
        Number,
    ),
    (
        Control::MidtoneHighThreshold,
        "Range Tuning",
        "Midtone High Threshold",
        Number,
    ),
    (
        Control::MidtoneLowThreshold,
        "Range Tuning",
        "Midtone Low Threshold",
        Number,
    ),
    (
        Control::ShadowThreshold,
        "Range Tuning",
        "Shadow Threshold",
        Number,
    ),
    (Control::Highlight, "Range Tuning", "Highlight", Number),
    (Control::Midtone, "Range Tuning", "Midtone", Number),
    (Control::Shadow, "Range Tuning", "Shadow", Number),
    (Control::MixWithOriginal, "", "Mix with Original", Number),
];

/// Top-level parameters that do not affect the rendered pixels.
const NO_MATTER_TOP: &[&str] = &["GPU Rendering"];

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// Allowed 1-based menu indices (by choice label).
    Menu(Vec<bool>),
    /// Must remain zero / `false`.
    Off,
    /// Must remain non-zero / `true`.
    On,
    /// Unknown or unsupported parameter: must remain at its default.
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
}

/// The mapped controls of one installed BCC+ Magic Sharp version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter IDs in `decide` whose keyframes/expressions must be checked.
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

fn menu_only_off(options: &[String]) -> Vec<bool> {
    options.iter().map(|opt| opt == "Off").collect()
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like BCC+ Magic Sharp.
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
            let in_pixel_chooser = groups
                .iter()
                .any(|g| *g == "Pixel Chooser / Mocha" || *g == "PixelChooser");

            // Inside Pixel Chooser / Mocha: only the top-level PixelChooser popup and
            // View Mask / Matte checkbox matter; all inactive Mask/Gradient/Matte child
            // controls (e.g. Mask Center, Gradient Center) are ignored while Off.
            if in_pixel_chooser {
                match (p.name.as_str(), &p.kind) {
                    ("PixelChooser", ParamKind::Popup { options }) => {
                        decide.push((p.id, Decides::Menu(menu_only_off(options))));
                    }
                    ("View Mask / Matte", ParamKind::Checkbox) => {
                        decide.push((p.id, Decides::Off));
                    }
                    _ => {}
                }
                continue;
            }

            // Mocha Mask and Track > Premultiplied: the GPU filter runs in premultiplied
            // space matching the default `true`; fall back cleanly if unchecked.
            if group == "Mocha Mask and Track" && p.name == "Premultiplied" {
                if matches!(p.kind, ParamKind::Checkbox) {
                    decide.push((p.id, Decides::On));
                }
                continue;
            }

            // Compare Mode: when Compare Mode == "Off", Wipe / Right Offset / Enabled
            // have no effect on the output.
            if group == "Compare Mode" {
                if p.name == "Compare Mode"
                    && let ParamKind::Popup { options } = &p.kind
                {
                    decide.push((p.id, Decides::Menu(menu_only_off(options))));
                }
                continue;
            }

            // Range Tuning > Range Preview: must stay "Off" so diagnostic range mattes
            // are rendered by the plug-in.
            if group == "Range Tuning"
                && p.name == "Range Preview"
                && let ParamKind::Popup { options } = &p.kind
            {
                decide.push((p.id, Decides::Menu(menu_only_off(options))));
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
                            | (Switch, ParamKind::Checkbox)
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
        (has(Control::SharpenAmount)
            && has(Control::SharpenRadius)
            && has(Control::EdgeSensitivity)
            && has(Control::FinePass)
            && has(Control::FineSharpen))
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
            Decides::Off => as_number(value).is_some_and(|v| v.abs() < 1e-6),
            Decides::On => as_number(value).is_some_and(|v| (v - 1.0).abs() < 1e-6),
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

    fn slider(id: u32, name: &str, value: f64, min: f64, max: f64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: min,
                valid_max: max,
                slider_min: min,
                slider_max: max,
                precision: 2,
                integer: false,
                display: "none".into(),
            },
            Some(Value::Float(value)),
        )
    }

    fn int_slider(id: u32, name: &str, value: i64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: 0.0,
                valid_max: 2_147_483_647.0,
                slider_min: 0.0,
                slider_max: 2_147_483_647.0,
                precision: 0,
                integer: true,
                display: "none".into(),
            },
            Some(Value::Int(value)),
        )
    }

    fn check(id: u32, name: &str, value: bool) -> EffectParamDef {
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

    pub fn magic_sharp_plugin() -> EffectDef {
        let mocha_default = b"MOCHA001\0\0\0\0\0\0\0\0MOCHZ001".to_vec();
        EffectDef {
            match_name: "BCC_MAGICSHARP".into(),
            name: " BCC+Magic Sharp".into(),
            category: "BCC Image Restoration".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                int_slider(1, "", 1),
                param(5, "Effect Presets & Docs", ParamKind::Button, None),
                param(2, "", ParamKind::Button, None),
                param(
                    15,
                    "",
                    ParamKind::ArbitraryData,
                    Some(Value::Bytes(Vec::new().into())),
                ),
                param(
                    17,
                    "Mocha Project Data",
                    ParamKind::ArbitraryData,
                    Some(Value::Bytes(mocha_default.into())),
                ),
                param(167, "Mocha Mask and Track", ParamKind::GroupStart, None),
                param(106, "Mocha Mask...", ParamKind::Button, None),
                check(101, "Premultiplied", true),
                param(100, "Pixel Chooser / Mocha", ParamKind::GroupStart, None),
                menu(
                    102,
                    "PixelChooser",
                    &["Off", "On", "Mask Unchosen Pixels", "View Matte Source"],
                    1,
                ),
                check(104, "View Mask / Matte", false),
                slider(105, "Intensity", 100.0, 0.0, 100.0),
                param(109, "Mask", ParamKind::GroupStart, None),
                param(
                    121,
                    "Mask Center",
                    ParamKind::Point,
                    Some(Value::Vec2([0.5, 0.5])),
                ),
                param(127, "", ParamKind::GroupEnd, None),
                param(128, "Gradient", ParamKind::GroupStart, None),
                param(
                    132,
                    "Center",
                    ParamKind::Point,
                    Some(Value::Vec2([0.5, 0.5])),
                ),
                param(140, "", ParamKind::GroupEnd, None),
                param(166, "", ParamKind::GroupEnd, None),
                param(237, "", ParamKind::GroupEnd, None),
                param(9000, "Compare Mode", ParamKind::GroupStart, None),
                menu(
                    9001,
                    "Compare Mode",
                    &["Off", "Side By Side", "Compare", "Compare with Below"],
                    1,
                ),
                check(9005, "Enabled", true),
                slider(9002, "Wipe", 50.0, 0.0, 100.0),
                slider(9006, "Right Offset", 0.0, -100.0, 100.0),
                param(9004, "", ParamKind::GroupEnd, None),
                slider(1000, "Sharpen Amount", 30.0, 0.0, 500.0),
                slider(1001, "Sharpen Threshold", 0.9, 0.0, 50.0),
                slider(1002, "Sharpen Radius", 1.6, 0.0, 10.0),
                slider(1003, "Edge Sensitivity", 95.0, 0.0, 100.0),
                param(1004, "Detail Tuning", ParamKind::GroupStart, None),
                check(1005, "Fine Pass", true),
                slider(1006, "Fine Sharpen", 250.0, 0.0, 500.0),
                check(1007, "Small Pass", false),
                slider(1008, "Small Sharpen", 50.0, 0.0, 500.0),
                check(1009, "Medium Pass", false),
                slider(1010, "Medium Sharpen", 100.0, 0.0, 500.0),
                check(1011, "Coarse Pass", false),
                slider(1012, "Coarse Sharpen", 100.0, 0.0, 500.0),
                param(1013, "", ParamKind::GroupEnd, None),
                param(1014, "Channel Tuning", ParamKind::GroupStart, None),
                slider(1015, "Luma", 100.0, 0.0, 200.0),
                slider(1016, "Chroma", 100.0, 0.0, 200.0),
                slider(1017, "Red", 100.0, 0.0, 200.0),
                slider(1018, "Green", 100.0, 0.0, 200.0),
                slider(1019, "Blue", 100.0, 0.0, 200.0),
                param(1020, "", ParamKind::GroupEnd, None),
                param(1021, "Range Tuning", ParamKind::GroupStart, None),
                check(1022, "High, Mid, Shadow On", false),
                menu(
                    1023,
                    "Range Preview",
                    &["Off", "Highlights", "Midtones", "Shadows"],
                    1,
                ),
                slider(1024, "Highlight Threshold", 88.0, 76.0, 100.0),
                slider(1025, "Midtone High Threshold", 64.0, 50.0, 75.0),
                slider(1026, "Midtone Low Threshold", 36.0, 25.0, 49.0),
                slider(1027, "Shadow Threshold", 12.0, 0.0, 24.0),
                slider(1028, "Highlight", 100.0, 0.0, 200.0),
                slider(1029, "Midtone", 100.0, 0.0, 200.0),
                slider(1030, "Shadow", 100.0, 0.0, 200.0),
                param(1031, "", ParamKind::GroupEnd, None),
                slider(16, "Mix with Original", 0.0, 0.0, 100.0),
                menu(
                    10,
                    "GPU Rendering",
                    &["Default", "16 bit float", "32 bit float", "Disabled"],
                    1,
                ),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn accepts_multi_band_config_with_stale_aep_ids_and_inactive_subcontrols() {
        let def = magic_sharp_plugin();
        let controls = Controls::of(&def).expect("controls");

        let mut values = vec![
            (1000, Value::Float(100.0)),
            (1001, Value::Float(2.0)),
            (1002, Value::Float(1.5)),
            (1003, Value::Float(97.3)),
            (1006, Value::Float(230.0)),
            (1007, Value::Bool(true)),
            (1008, Value::Float(100.0)),
            // Modified while Medium Pass == false:
            (1010, Value::Float(10.0)),
            // Modified while Range Tuning == false:
            (1025, Value::Float(50.0)),
            (1027, Value::Float(23.8)),
            (1029, Value::Float(150.0)),
            (1030, Value::Float(120.0)),
            // Modified while Compare Mode == Off:
            (9002, Value::Float(52.68)),
            (9006, Value::Float(15.0)),
            // Modified while PixelChooser == Off:
            (121, Value::Vec2([1080.0, 1080.0])),
            (132, Value::Vec2([1080.0, 1080.0])),
            // GPU Rendering hint ignored:
            (10, Value::Int(4)),
            // Stale FX-Editor IDs not in plugin.params:
            (27, Value::Int(0)),
            (240, Value::Int(1)),
            (252, Value::Vec2([1080.0, 2116.8])),
            (369, Value::Int(0)),
        ];
        assert!(controls.draws(&values, &[]));
        // Active Range Tuning with Range Preview == Off is supported natively.
        values.push((1022, Value::Bool(true)));
        assert!(controls.draws(&values, &[]));
        // Stale IDs are never added to `deciding`.
        assert!(!controls.deciding.contains(&27));
        assert!(!controls.deciding.contains(&240));
        assert!(!controls.deciding.contains(&1000));
    }

    #[test]
    fn falls_back_for_unsupported_modes_and_keyframes() {
        let def = magic_sharp_plugin();
        let controls = Controls::of(&def).expect("controls");

        // PixelChooser != Off
        assert!(!controls.draws(&[(102, Value::Int(2))], &[]));
        // View Mask / Matte == true
        assert!(!controls.draws(&[(104, Value::Bool(true))], &[]));
        // Premultiplied == false
        assert!(!controls.draws(&[(101, Value::Bool(false))], &[]));
        // Compare Mode != Off
        assert!(!controls.draws(&[(9001, Value::Int(2))], &[]));
        // Range Preview != Off
        assert!(!controls.draws(&[(1023, Value::Int(2))], &[]));
        // Non-default Mocha Project Data blob
        assert!(!controls.draws(&[(17, Value::Bytes(vec![1, 2, 3, 4].into()))], &[]));

        // Animated Compare Mode triggers fallback from frame 0
        let key = ParameterKeys {
            id: 9001,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Int(2)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[key]));

        // Expression on Range Preview triggers fallback
        let expr = ParameterKeys {
            id: 1023,
            keys: Vec::new(),
            spatial: false,
            expression: Some("2".into()),
        };
        assert!(!controls.draws(&[], &[expr]));

        // Unknown param in a newer plugin version falls back when non-default
        let mut extended = def;
        extended
            .params
            .push(slider(2000, "Future Feature", 0.0, 0.0, 100.0));
        let ext_controls = Controls::of(&extended).expect("extended controls");
        assert!(ext_controls.draws(&[(2000, Value::Float(0.0))], &[]));
        assert!(!ext_controls.draws(&[(2000, Value::Float(5.0))], &[]));
    }
}
