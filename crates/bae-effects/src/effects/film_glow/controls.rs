//! Where an installed BCC+ Film Glow (`BCC_FILMGLOW`) has the controls of its
//! threshold/boost/desat extraction, separable blur, and composite, found by name
//! and group, and whether BAE draws an effect with what they are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale
//! `.aep` parameter IDs absent from `plugin.params` (such as legacy FX-Editor IDs
//! serialized by older Continuum versions) never trigger fallback.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of BCC+ Film Glow that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    View,
    Intensity,
    Color,
    Radius,
    RadiusX,
    RadiusY,
    Threshold,
    EdgeMode,
    BlendMode,
    MixWithOriginal,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Color,
    Menu,
}

use Kind::{Color, Menu, Number};

/// `(control, group, name, kind)` — group `""` matches top-level controls.
const CONTROLS: &[(Control, &str, &str, Kind)] = &[
    (Control::View, "", "View", Menu),
    (Control::Intensity, "", "Intensity", Number),
    (Control::Color, "", "Color", Color),
    (Control::Radius, "", "Radius", Number),
    (Control::RadiusX, "", "Radius X", Number),
    (Control::RadiusY, "", "Radius Y", Number),
    (Control::Threshold, "", "Threshold", Number),
    (Control::EdgeMode, "", "Edge Mode", Menu),
    (Control::BlendMode, "Extras", "Blend Mode", Menu),
    (Control::MixWithOriginal, "", "Mix with Original", Number),
];

/// Top-level parameters that do not affect the rendered pixels.
const NO_MATTER_TOP: &[&str] = &["GPU Rendering"];

/// Canonical `View` choice values returned by [`Controls::choice`].
pub(super) const VIEW_OUTPUT: i64 = 1;
pub(super) const VIEW_GLOW: i64 = 2;
pub(super) const VIEW_THRESHOLD: i64 = 3;
pub(super) const VIEW_THRESHOLD_BOOST_DESAT: i64 = 4;

/// Canonical `Edge Mode` choice values returned by [`Controls::choice`].
pub(super) const EDGE_TRANSPARENT: i64 = 1;
pub(super) const EDGE_REPEAT: i64 = 2;
pub(super) const EDGE_REFLECT: i64 = 3;

/// Canonical `Extras > Blend Mode` choice values returned by [`Controls::choice`].
pub(super) const BLEND_NORMAL: i64 = 2;
pub(super) const BLEND_SCREEN: i64 = 6;
pub(super) const BLEND_ADD: i64 = 14;

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// Allowed 1-based menu indices (by choice label).
    Menu(Vec<bool>),
    /// Must remain zero / `false`.
    Off,
    /// Must remain non-zero / `true`.
    On,
    /// Layer parameter must remain unassigned.
    NoLayer,
    /// Color parameter must remain black (`[0, 0, 0, _]`).
    Black,
    /// Unknown or uncalibrated parameter: must remain at its default.
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
    /// For menu controls: maps 0-based choice index to canonical choice value (0 = unsupported).
    choices: Vec<i64>,
}

/// The mapped controls of one installed BCC+ Film Glow version.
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

fn view_choices(options: &[String]) -> Vec<i64> {
    options
        .iter()
        .map(|opt| match opt.as_str() {
            "Output" => VIEW_OUTPUT,
            "Glow" => VIEW_GLOW,
            "Threshold" => VIEW_THRESHOLD,
            "Threshold w Boost + Desat" => VIEW_THRESHOLD_BOOST_DESAT,
            _ => 0,
        })
        .collect()
}

fn edge_choices(options: &[String]) -> Vec<i64> {
    options
        .iter()
        .map(|opt| match opt.as_str() {
            "Transparent" => EDGE_TRANSPARENT,
            "Repeat" => EDGE_REPEAT,
            "Reflect" => EDGE_REFLECT,
            _ => 0,
        })
        .collect()
}

fn blend_choices(options: &[String]) -> Vec<i64> {
    options
        .iter()
        .map(|opt| match opt.as_str() {
            "Normal" => BLEND_NORMAL,
            "Screen" => BLEND_SCREEN,
            "Add" => BLEND_ADD,
            _ => 0,
        })
        .collect()
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like BCC+ Film Glow.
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
            // View Mask / Matte checkbox matter; inactive Mask/Gradient/Matte children
            // (such as Mask Center / Gradient Center) are ignored while Off.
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

            // Mocha Mask and Track > Premultiplied must stay On.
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

            // Beat Reactor: when Enable == false, all Audio Sampler / Spectrum / Graph
            // sub-controls (including resolution-scaled corner points) are inactive.
            let in_beat_reactor = groups.contains(&"Beat Reactor");
            if in_beat_reactor {
                if group == "Beat Reactor"
                    && p.name == "Enable"
                    && matches!(p.kind, ParamKind::Checkbox)
                {
                    decide.push((p.id, Decides::Off));
                }
                continue;
            }

            // RGB Independent & Secondary Glow child groups are inactive while their
            // top-level enable checkboxes remain Off (checked below).
            if groups
                .iter()
                .any(|g| *g == "RGB Independent" || *g == "Secondary Glow")
            {
                continue;
            }

            if group.is_empty() && NO_MATTER_TOP.contains(&p.name.as_str()) {
                continue;
            }

            // Explicit fallback checks on known advanced Film Glow controls.
            match (group, p.name.as_str(), &p.kind) {
                ("", "Allow Resizing", ParamKind::Checkbox)
                | ("", "RGB Independent Glows", ParamKind::Checkbox)
                | ("", "Enable Secondary Glow", ParamKind::Checkbox)
                | ("", "Glow from Alpha", ParamKind::Slider { .. })
                | ("", "Glow Under Source", ParamKind::Slider { .. }) => {
                    decide.push((p.id, Decides::Off));
                    continue;
                }
                ("", "Glow Matte Layer", ParamKind::Layer) => {
                    decide.push((p.id, Decides::NoLayer));
                    continue;
                }
                // Glow Matte Type has no effect when Glow Matte Layer is unset.
                ("", "Glow Matte Type", ParamKind::Popup { .. }) => {
                    continue;
                }
                ("Extras", "Threshold Color", ParamKind::Color) => {
                    decide.push((p.id, Decides::Black));
                    continue;
                }
                _ => {}
            }

            let known = CONTROLS.iter().find(|(control, want_group, name, kind)| {
                *want_group == group
                    && *name == p.name
                    && found.iter().all(|f| f.control != *control)
                    && matches!(
                        (kind, &p.kind),
                        (Number, ParamKind::Slider { .. } | ParamKind::Angle)
                            | (Color, ParamKind::Color)
                            | (Menu, ParamKind::Popup { .. })
                    )
            });

            if let Some((control, ..)) = known {
                let choices = match (&control, &p.kind) {
                    (Control::View, ParamKind::Popup { options }) => {
                        let mapped = view_choices(options);
                        let allowed = mapped.iter().map(|&c| c != 0).collect();
                        decide.push((p.id, Decides::Menu(allowed)));
                        mapped
                    }
                    (Control::EdgeMode, ParamKind::Popup { options }) => {
                        let mapped = edge_choices(options);
                        let allowed = mapped.iter().map(|&c| c != 0).collect();
                        decide.push((p.id, Decides::Menu(allowed)));
                        mapped
                    }
                    (Control::BlendMode, ParamKind::Popup { options }) => {
                        let mapped = blend_choices(options);
                        let allowed = mapped.iter().map(|&c| c != 0).collect();
                        decide.push((p.id, Decides::Menu(allowed)));
                        mapped
                    }
                    _ => Vec::new(),
                };
                found.push(Found {
                    control: *control,
                    id: p.id,
                    default: p.default.clone(),
                    choices,
                });
            } else {
                // Includes Desaturation (must stay 100), Boost Alpha (must stay 100),
                // Mocha Project Data, and any unknown future parameters.
                decide.push((p.id, Decides::Stays(p.default.clone())));
            }
        }

        let has = |c| found.iter().any(|f| f.control == c);
        (has(Control::View)
            && has(Control::Intensity)
            && has(Control::Color)
            && has(Control::Radius)
            && has(Control::RadiusX)
            && has(Control::RadiusY)
            && has(Control::Threshold)
            && has(Control::EdgeMode)
            && has(Control::BlendMode))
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
        let found = self.place(control)?;
        let idx = chosen(value(found.id).or(found.default.as_ref())?)?;
        let c = *found.choices.get(idx)?;
        (c != 0).then_some(c)
    }

    fn drawn(&self, id: u32, value: &Value) -> bool {
        let Some((_, decides)) = self.decide.iter().find(|d| d.0 == id) else {
            return true;
        };
        match decides {
            Decides::Menu(drawn) => chosen(value).and_then(|n| drawn.get(n)) == Some(&true),
            Decides::Off => as_number(value).is_some_and(|v| v.abs() < 1e-6),
            Decides::On => as_number(value).is_some_and(|v| (v - 1.0).abs() < 1e-6),
            Decides::NoLayer => match value {
                Value::PrimRef(_) => false,
                Value::String(path) => path.is_empty(),
                Value::Int(i) => *i == 0,
                _ => true,
            },
            Decides::Black => match value {
                Value::Color([r, g, b, _]) => r.abs() < 1e-4 && g.abs() < 1e-4 && b.abs() < 1e-4,
                _ => false,
            },
            Decides::Stays(default) => {
                let default = default.as_ref();
                match (as_number(value), default.and_then(as_number)) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    _ => match (value, default) {
                        (Value::Color([r1, g1, b1, a1]), Some(Value::Color([r2, g2, b2, a2]))) => {
                            (r1 - r2).abs() < 1e-4
                                && (g1 - g2).abs() < 1e-4
                                && (b1 - b2).abs() < 1e-4
                                && (a1 - a2).abs() < 1e-4
                        }
                        _ => default == Some(value),
                    },
                }
            }
        }
    }

    /// Whether BAE draws an effect instance across all keyframes and expressions.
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
    use bae_model::{EffectParamDef, Keyframe, PluginRef, PrimPath};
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

    fn checkbox(id: u32, name: &str, default: bool) -> EffectParamDef {
        param(id, name, ParamKind::Checkbox, Some(Value::Bool(default)))
    }

    fn popup(id: u32, name: &str, options: &[&str], default: i64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Popup {
                options: options.iter().map(|s| (*s).into()).collect(),
            },
            Some(Value::Int(default)),
        )
    }

    fn color(id: u32, name: &str, rgba: [f64; 4]) -> EffectParamDef {
        param(id, name, ParamKind::Color, Some(Value::Color(rgba)))
    }

    fn group_start(id: u32, name: &str) -> EffectParamDef {
        param(id, name, ParamKind::GroupStart, None)
    }

    fn group_end(id: u32) -> EffectParamDef {
        param(id, "", ParamKind::GroupEnd, None)
    }

    pub(crate) fn bcc_film_glow() -> EffectDef {
        let mocha_default = b"MOCHA001\0\0\0\0\0\0\0\0MOCHZ001".to_vec();
        EffectDef {
            match_name: "BCC_FILMGLOW".into(),
            name: " BCC+Film Glow".into(),
            category: "BCC Lights".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                int_slider(1, "", 1),
                param(5, "Effect Presets & Docs", ParamKind::Display, None),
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
                group_start(167, "Mocha Mask and Track"),
                param(106, "Mocha Mask...", ParamKind::Button, None),
                checkbox(101, "Premultiplied", true),
                group_start(100, "Pixel Chooser / Mocha"),
                popup(
                    102,
                    "PixelChooser",
                    &["Off", "On", "Mask Unchosen Pixels", "View Matte Source"],
                    1,
                ),
                checkbox(104, "View Mask / Matte", false),
                group_start(109, "Mask"),
                param(
                    121,
                    "Mask Center",
                    ParamKind::Point,
                    Some(Value::Vec2([0.0, 0.0])),
                ),
                group_end(127),
                group_start(128, "Gradient"),
                param(
                    132,
                    "Center",
                    ParamKind::Point,
                    Some(Value::Vec2([0.0, 0.0])),
                ),
                group_end(140),
                group_end(166),
                group_end(237),
                group_start(9000, "Compare Mode"),
                popup(
                    9001,
                    "Compare Mode",
                    &["Off", "Side By Side", "Compare", "Compare with Below"],
                    1,
                ),
                checkbox(9005, "Enabled", true),
                slider(9002, "Wipe", 50.0, 0.0, 100.0),
                slider(9006, "Right Offset", 0.0, -100.0, 100.0),
                group_end(9004),
                group_start(8000, "Beat Reactor"),
                checkbox(8001, "Enable", false),
                group_start(8009, "Audio Samplers"),
                param(
                    8070,
                    "Sampler Corner 1",
                    ParamKind::Point,
                    Some(Value::Vec2([0.0, 0.0])),
                ),
                group_end(8049),
                group_start(8062, "Audio Graph Options"),
                param(
                    8064,
                    "Graph Top Left Corner",
                    ParamKind::Point,
                    Some(Value::Vec2([0.0, 0.0])),
                ),
                group_end(8066),
                group_end(8067),
                checkbox(25, "Allow Resizing", false),
                popup(
                    1001,
                    "View",
                    &["Output", "Glow", "Threshold", "Threshold w Boost + Desat"],
                    1,
                ),
                slider(1002, "Intensity", 62.0, 0.0, 2000.0),
                color(1003, "Color", [1.0, 1.0, 1.0, 1.0]),
                slider(1004, "Radius", 30.0, 0.0, 300.0),
                slider(1005, "Radius X", 100.0, 0.0, 500.0),
                slider(1006, "Radius Y", 100.0, 0.0, 500.0),
                slider(1007, "Desaturation", 100.0, 0.0, 500.0),
                slider(1008, "Threshold", 37.0, 0.0, 100.0),
                slider(1009, "Glow from Alpha", 0.0, 0.0, 100.0),
                slider(1010, "Boost Alpha", 100.0, 0.0, 100.0),
                slider(1011, "Glow Under Source", 0.0, 0.0, 100.0),
                popup(
                    1012,
                    "Edge Mode",
                    &["Transparent", "Repeat", "Reflect", "Wrap"],
                    3,
                ),
                checkbox(1013, "RGB Independent Glows", false),
                group_start(1014, "RGB Independent"),
                slider(1015, "Red Radius", 100.0, 0.0, 500.0),
                group_end(1024),
                checkbox(1031, "Enable Secondary Glow", false),
                group_start(1032, "Secondary Glow"),
                slider(1033, "Intensity", 50.0, 0.0, 2000.0),
                group_end(1042),
                param(1025, "Glow Matte Layer", ParamKind::Layer, None),
                popup(
                    1026,
                    "Glow Matte Type",
                    &[
                        "Color",
                        "Color Inverted",
                        "Luma",
                        "Luma Inverted",
                        "Alpha",
                        "Alpha Inverted",
                    ],
                    1,
                ),
                group_start(1027, "Extras"),
                color(1028, "Threshold Color", [0.0, 0.0, 0.0, 1.0]),
                popup(
                    1029,
                    "Blend Mode",
                    &[
                        "None",
                        "Normal",
                        "Lighten",
                        "Darken",
                        "Multiply",
                        "Screen",
                        "Difference",
                        "Lighter",
                        "Darker",
                        "ScaleMultiply",
                        "ScaleScreen",
                        "DifferenceX2",
                        "DifferenceX4",
                        "Add",
                        "Subtract",
                        "Overlay",
                        "SoftLight",
                        "HardLight",
                        "Hue",
                        "Saturation",
                        "Color",
                        "Lightness",
                        "Under",
                    ],
                    6,
                ),
                group_end(1030),
                slider(16, "Mix with Original", 0.0, 0.0, 100.0),
                popup(
                    10,
                    "GPU Rendering",
                    &["Default", "16 bit float", "32 bit float", "Disabled"],
                    1,
                ),
            ],
            thread_safe: true,
            gpu: true,
        }
    }

    #[test]
    fn maps_bikeriders_config_with_stale_ids_and_inactive_subcontrols() {
        let plugin = bcc_film_glow();
        let controls = Controls::of(&plugin).expect("controls must map");
        let vals = vec![
            // Stale FX-Editor IDs absent from plugin.params
            (27, Value::Int(0)),
            (240, Value::Int(1)),
            (369, Value::Int(0)),
            (8076, Value::Int(0)),
            // Inactive PixelChooser / Beat Reactor / Compare / RGB / Secondary sub-controls
            (121, Value::Vec2([1080.0, 1080.0])),
            (132, Value::Vec2([1080.0, 1080.0])),
            (8064, Value::Vec2([10.8, 10.8])),
            (8070, Value::Vec2([0.0, 1080.0])),
            (9002, Value::Float(75.0)),
            (1015, Value::Float(250.0)),
            (1033, Value::Float(120.0)),
            (1026, Value::Int(3)),
            (10, Value::Int(4)),
            // Active Bikeriders Film Glow controls
            (1001, Value::Int(1)),
            (1002, Value::Float(15.0)),
            (1003, Value::Color([0.9137, 0.6856, 0.5081, 1.0])),
            (1004, Value::Float(36.0)),
            (1008, Value::Float(27.0)),
            (1012, Value::Int(3)),
            (1029, Value::Int(6)),
            (16, Value::Float(0.0)),
        ];
        assert!(controls.draws(&vals, &[]));
        // Supported alternate Views, Edge Modes, and Blend Modes also draw.
        for view in [1, 2, 3, 4] {
            assert!(controls.draws(&[(1001, Value::Int(view))], &[]));
        }
        for edge in [1, 2, 3] {
            assert!(controls.draws(&[(1012, Value::Int(edge))], &[]));
        }
        for blend in [2, 6, 14] {
            assert!(controls.draws(&[(1029, Value::Int(blend))], &[]));
        }
    }

    #[test]
    fn falls_back_on_unsupported_modes_and_controls() {
        let plugin = bcc_film_glow();
        let controls = Controls::of(&plugin).expect("controls must map");

        let cases: &[(&str, u32, Value)] = &[
            ("PixelChooser On", 102, Value::Int(2)),
            ("View Mask / Matte", 104, Value::Bool(true)),
            ("Premultiplied Off", 101, Value::Bool(false)),
            (
                "Mocha Project Data modified",
                17,
                Value::Bytes(vec![1, 2, 3].into()),
            ),
            ("Compare Mode Side By Side", 9001, Value::Int(2)),
            ("Beat Reactor Enable", 8001, Value::Bool(true)),
            ("Allow Resizing", 25, Value::Bool(true)),
            ("Desaturation != 100", 1007, Value::Float(50.0)),
            ("Glow from Alpha != 0", 1009, Value::Float(25.0)),
            ("Boost Alpha != 100", 1010, Value::Float(50.0)),
            ("Glow Under Source != 0", 1011, Value::Float(10.0)),
            ("Edge Mode Wrap", 1012, Value::Int(4)),
            ("RGB Independent Glows", 1013, Value::Bool(true)),
            ("Enable Secondary Glow", 1031, Value::Bool(true)),
            (
                "Glow Matte Layer set",
                1025,
                Value::PrimRef(PrimPath::new("/comp/matte").unwrap()),
            ),
            (
                "Threshold Color non-black",
                1028,
                Value::Color([0.1, 0.0, 0.0, 1.0]),
            ),
            ("Blend Mode Multiply", 1029, Value::Int(5)),
            ("Blend Mode Overlay", 1029, Value::Int(16)),
            ("Blend Mode None", 1029, Value::Int(1)),
            ("Unknown top-level id=1 changed", 1, Value::Int(2)),
        ];

        for (label, id, val) in cases {
            assert!(
                !controls.draws(&[(*id, val.clone())], &[]),
                "expected fallback for {label}"
            );
        }

        // Keyframed deciding control crossing into an unsupported value falls back.
        let bad_key = ParameterKeys {
            id: 1012,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Int(4)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[bad_key]));

        // Expression on a deciding control falls back; expression on Intensity/Color stays on GPU.
        let deciding_expr = ParameterKeys {
            id: 1011,
            keys: Vec::new(),
            spatial: false,
            expression: Some("time * 10".into()),
        };
        assert!(!controls.draws(&[], &[deciding_expr]));

        let color_expr = ParameterKeys {
            id: 1003,
            keys: Vec::new(),
            spatial: false,
            expression: Some("effect(\"LSColorBinding\")(1)".into()),
        };
        assert!(controls.draws(&[], &[color_expr]));
    }
}
