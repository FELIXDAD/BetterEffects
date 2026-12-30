//! Maps an installed BorisFX `BCC Rays Textured OBSOLETE` (`BCC3Rays Textured`)
//! parameter schema by name and group path, and decides whether BAE can render an
//! effect instance natively on the GPU across all keyframes and expressions.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of `BCC3Rays Textured` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    TextureMode,
    TextureAmount,
    TextureScale,
    TextureFlowRate,
    TextureFlowDirection,
    TextureMorphStart,
    TextureMorphRate,
    TextureRadius,
    TextureFalloff,
    LightSource,
    Intensity,
    RayLength,
    Look,
    ExtendRays,
    ContractRays,
    HoldoutRadius,
    ColorMode,
    Color1,
    Color2On,
    Color2,
    Color3On,
    Color3,
    Color4On,
    Color4,
    Color5On,
    Color5,
    Color6,
    BlackPoint,
    WhitePoint,
    Squeeze,
    GradientOffset,
    ApplyMode,
    SourceThreshold,
    LightThreshold,
    SourceOpacity,
    LightOpacity,
    MixWithOriginal,
    LightFrom,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Point,
    Switch,
    Color,
    Menu(&'static [(&'static str, i64)]),
}

use Kind::{Color, Menu, Number, Point, Switch};

/// Parameter descriptor: `(control, group, name, kind)`.
/// Empty group `""` matches top-level parameters.
const CONTROLS: &[(Control, &str, &str, Kind)] = &[
    (
        Control::TextureMode,
        "",
        "Texture Mode",
        Menu(&[("On", 0), ("View", 1), ("Off", 2)]),
    ),
    (Control::TextureAmount, "", "Texture Amount", Number),
    (Control::TextureScale, "", "Texture Scale", Number),
    (
        Control::TextureFlowRate,
        "Noise Map Texture",
        "Texture Flow Rate",
        Number,
    ),
    // Plugin spells this "Texture Flow Directon" (missing 'i'); also accept corrected spelling.
    (
        Control::TextureFlowDirection,
        "Noise Map Texture",
        "Texture Flow Directon",
        Number,
    ),
    (
        Control::TextureFlowDirection,
        "Noise Map Texture",
        "Texture Flow Direction",
        Number,
    ),
    (
        Control::TextureMorphStart,
        "Noise Map Texture",
        "Texture Morph Start",
        Number,
    ),
    (
        Control::TextureMorphRate,
        "Noise Map Texture",
        "Texture Morph Rate",
        Number,
    ),
    (
        Control::TextureRadius,
        "Noise Map Texture",
        "Texture Radius",
        Number,
    ),
    (
        Control::TextureFalloff,
        "Noise Map Texture",
        "Texture Falloff",
        Number,
    ),
    (Control::LightSource, "", "Light Source", Point),
    (Control::Intensity, "", "Intensity", Number),
    (Control::RayLength, "", "Ray Length", Number),
    (
        Control::Look,
        "",
        "Look",
        Menu(&[("Default", 0), ("Custom", 1)]),
    ),
    (Control::ExtendRays, "Custom Look", "Extend Rays", Number),
    (
        Control::ContractRays,
        "Custom Look",
        "Contract Rays",
        Number,
    ),
    (
        Control::HoldoutRadius,
        "Custom Look",
        "Holdout Radius",
        Number,
    ),
    (
        Control::ColorMode,
        "",
        "Color",
        Menu(&[("Colorize", 0), ("Image", 1), ("Light Matte", 2)]),
    ),
    (Control::Color1, "Colorize", "Color 1", Color),
    (Control::Color2On, "Colorize", "Color 2 On", Switch),
    (Control::Color2, "Colorize", "Color 2", Color),
    (Control::Color3On, "Colorize", "Color 3 On", Switch),
    (Control::Color3, "Colorize", "Color 3", Color),
    (Control::Color4On, "Colorize", "Color 4 On", Switch),
    (Control::Color4, "Colorize", "Color 4", Color),
    (Control::Color5On, "Colorize", "Color 5 On", Switch),
    (Control::Color5, "Colorize", "Color 5", Color),
    (Control::Color6, "Colorize", "Color 6", Color),
    (Control::BlackPoint, "Colorize", "Black Point", Number),
    (Control::WhitePoint, "Colorize", "White Point", Number),
    (Control::Squeeze, "Colorize", "Squeeze", Number),
    (
        Control::GradientOffset,
        "Colorize",
        "Gradient Offset",
        Number,
    ),
    (
        Control::ApplyMode,
        "",
        "Apply Mode",
        Menu(&[
            ("Behind", 0),
            ("None", 1),
            ("In Front", 2),
            ("Lighten", 3),
            ("Darken", 4),
            ("Multiply", 5),
            ("Screen", 6),
            ("Add", 7),
            ("Overlay", 8),
            ("Soft Light", 9),
            ("Hard Light", 10),
        ]),
    ),
    (
        Control::SourceThreshold,
        "Composite",
        "Source Threshold",
        Number,
    ),
    (
        Control::LightThreshold,
        "Composite",
        "Light Threshold",
        Number,
    ),
    (
        Control::SourceOpacity,
        "Composite",
        "Source Opacity",
        Number,
    ),
    (Control::LightOpacity, "Composite", "Light Opacity", Number),
    (
        Control::MixWithOriginal,
        "Composite",
        "Mix w Original",
        Number,
    ),
    (
        Control::LightFrom,
        "",
        "Light From",
        Menu(&[
            ("Luma", 0),
            ("Alpha", 1),
            ("Red", 2),
            ("Green", 3),
            ("Blue", 4),
        ]),
    ),
];

/// Top-level Legacy PixelChooser parameters that follow `"Legacy PixelChooser"`
/// without a wrapping group; inactive whenever `Legacy PixelChooser == Off`.
const LEGACY_PC_CHILDREN: &[&str] = &[
    "PC Intensity",
    "PixelChooser Target",
    "Mask",
    "Shape",
    "Point 1",
    "Point 2",
    "From",
    "To",
    "Scale",
    "Stretch/Direction",
    "Region Blend",
    "Reverse Range",
    "Channel",
    "PC Layer",
    "Type",
    "Black/Threshold/From",
    "White/To",
    "Matte Softness",
    "Color",
    "Blur Matte",
    "Choke Matte",
    "Invert Matte",
];

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// Menu option indices BAE handles (by label).
    Menu(Vec<bool>),
    /// Must remain at zero / false.
    Off,
    /// Layer parameter must remain unassigned.
    NoLayer,
    /// Must remain at its schema default (e.g., `Mocha Data0` or unknown params).
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
    numbers: Vec<Option<i64>>,
}

/// The mapped controls of one installed `BCC3Rays Textured` definition.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter ids whose keyframes/expressions must be inspected before taking over.
    /// Never includes `Color 1..6` (which carry `LSColorBinding` expressions in projects).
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

fn menu_only(kind: &ParamKind, allowed: &[&str]) -> Option<Decides> {
    let ParamKind::Popup { options } = kind else {
        return None;
    };
    let drawn = options
        .iter()
        .map(|opt| allowed.iter().any(|a| opt == a))
        .collect();
    Some(Decides::Menu(drawn))
}

impl Controls {
    /// Maps controls of `plugin`; returns `None` if it does not match `BCC3Rays Textured`.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        let mut found: Vec<Found> = Vec::new();
        let mut decide: Vec<(u32, Decides)> = Vec::new();
        let mut groups: Vec<&str> = Vec::new();
        let mut in_legacy_pc = false;

        for p in &plugin.params {
            match p.kind {
                ParamKind::GroupStart => {
                    in_legacy_pc = false;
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
            let top_group = groups.first().copied().unwrap_or("");
            let group = groups.last().copied().unwrap_or("");

            // Beat Reactor group: gated by top-level `Enable Beat Reactor`.
            if top_group == "Beat Reactor" {
                continue;
            }

            // PixelChooser / Mocha group and its Mask/Matte subgroups:
            // gated by PixelChooser == Off, View Mask / Matte == false, Render Legacy PixelChooser == false.
            if top_group == "PixelChooser / Mocha" {
                if group == "PixelChooser / Mocha" {
                    match p.name.as_str() {
                        "PixelChooser" => {
                            if let Some(d) = menu_only(&p.kind, &["Off"]) {
                                decide.push((p.id, d));
                            }
                        }
                        "View Mask / Matte" | "Render Legacy PixelChooser" => {
                            decide.push((p.id, Decides::Off));
                        }
                        _ => {}
                    }
                }
                continue;
            }

            // Motion Tracker / Mocha group:
            // Note that `Apply` inside this group defaults to 2 ("Light Source") even when
            // no tracking data is present; check `Mocha Data0`, `Show Motion Path`, and offsets.
            if top_group == "Motion Tracker / Mocha" {
                match p.name.as_str() {
                    "Mocha Data0" => decide.push((p.id, Decides::Stays(p.default.clone()))),
                    "Show Motion Path" | "Offset X" | "Offset Y" => {
                        decide.push((p.id, Decides::Off));
                    }
                    "Apply" | "Smooth Motion" => {}
                    _ => decide.push((p.id, Decides::Stays(p.default.clone()))),
                }
                continue;
            }

            // Edges group: only active when Light From selects an edge/cartoon mode (which falls back).
            if top_group == "Edges" {
                continue;
            }

            // Texture (Strings/Shimmer) group: gated by top-level `Texture == Off`.
            if top_group == "Texture" {
                continue;
            }

            // Top-level flat Legacy PixelChooser parameters (between `Legacy PixelChooser` and `Enable Beat Reactor`).
            if group.is_empty() {
                if p.name == "Legacy PixelChooser" {
                    if let Some(d) = menu_only(&p.kind, &["Off"]) {
                        decide.push((p.id, d));
                    }
                    in_legacy_pc = true;
                    continue;
                }
                if p.name == "Enable Beat Reactor" {
                    in_legacy_pc = false;
                    decide.push((p.id, Decides::Off));
                    continue;
                }
                if in_legacy_pc && LEGACY_PC_CHILDREN.contains(&p.name.as_str()) {
                    continue;
                }
                in_legacy_pc = false;
            }

            // Explicit gated / fallback-only controls.
            match (group, p.name.as_str()) {
                ("Noise Map Texture", "Downsample") => {
                    if let Some(d) = menu_only(&p.kind, &["Off"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("Noise Map Texture", "Texture Bias") => {
                    decide.push((p.id, Decides::Off));
                    continue;
                }
                ("", "Ray Style") => {
                    if let Some(d) = menu_only(&p.kind, &["Detailed"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("", "Color Source Layer") => {
                    decide.push((p.id, Decides::NoLayer));
                    continue;
                }
                ("Colorize", "Color Space") => {
                    if let Some(d) = menu_only(&p.kind, &["RGB"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("Colorize", "Loop") => {
                    if let Some(d) = menu_only(&p.kind, &["Off"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("Colorize", "Loop Count") => {
                    // Inactive when Loop == Off.
                    continue;
                }
                ("Colorize", "Hue" | "Saturation") => {
                    decide.push((p.id, Decides::Off));
                    continue;
                }
                ("Composite", "Reduce Flicker") => {
                    if let Some(d) = menu_only(&p.kind, &["Off"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("", "Texture") => {
                    if let Some(d) = menu_only(&p.kind, &["Off"]) {
                        decide.push((p.id, d));
                    }
                    continue;
                }
                ("", "Texture Intensity") => {
                    // Inactive when top-level `Texture` (Strings/Shimmer) == Off.
                    continue;
                }
                ("", "Expand Source %") => {
                    decide.push((p.id, Decides::Off));
                    continue;
                }
                ("", "Apply") => {
                    // Top-level AE native Motion Tracker apply target.
                    if let Some(d) = menu_only(&p.kind, &["None"]) {
                        decide.push((p.id, d));
                    }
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
                            | (Point, ParamKind::Point)
                            | (Switch, ParamKind::Checkbox)
                            | (Color, ParamKind::Color)
                            | (Menu(_), ParamKind::Popup { .. })
                    )
            });

            let mut numbers = Vec::new();
            match (known, &p.kind) {
                (Some((_, _, _, Menu(texts))), ParamKind::Popup { options }) => {
                    let here = |text: &String| texts.iter().find(|(t, _)| t == text).map(|t| t.1);
                    numbers = options.iter().map(here).collect();
                    let drawn = numbers.iter().map(Option::is_some).collect();
                    decide.push((p.id, Decides::Menu(drawn)));
                }
                (Some((_, _, _, Number | Point | Switch | Color)), _) => {}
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
        (has(Control::LightSource)
            && has(Control::RayLength)
            && has(Control::Intensity)
            && has(Control::TextureMode)
            && has(Control::ColorMode)
            && has(Control::ApplyMode)
            && has(Control::LightFrom))
        .then(|| {
            let mut deciding: Vec<u32> = decide.iter().map(|d| d.0).collect();
            // Custom Look sliders only affect output when Look == Custom; include them
            // in deciding so animated Custom Look controls are checked conditionally.
            for c in [
                Control::ExtendRays,
                Control::ContractRays,
                Control::HoldoutRadius,
            ] {
                if let Some(f) = found.iter().find(|f| f.control == c)
                    && !deciding.contains(&f.id)
                {
                    deciding.push(f.id);
                }
            }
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
            Decides::Off => as_number(value).is_some_and(|v| v.abs() < 1e-6),
            Decides::NoLayer => match value {
                Value::PrimRef(_) => false,
                Value::String(path) => path.is_empty(),
                _ => true,
            },
            Decides::Stays(default) => {
                let default = default.as_ref();
                match (as_number(value), default.and_then(as_number)) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-6,
                    _ => default == Some(value),
                }
            }
        }
    }

    /// Whether BAE draws an effect instance across all keyframes and expressions.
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

        // Look == Custom (1): only allow when Extend Rays (15) and Contract Rays (0) stay default,
        // since non-default custom ray-shaping profiles are uncalibrated.
        let value = |id| values.iter().find(|(k, _)| *k == id).map(|(_, v)| v);
        let is_custom_look = self.choice(Control::Look, value) == Some(1)
            || self.place(Control::Look).is_some_and(|c| {
                keys.iter().any(|k| {
                    k.id == c.id
                        && (k.expression.is_some()
                            || k.keys.iter().any(|kf| {
                                chosen(&kf.keyframe.value)
                                    .and_then(|n| c.numbers.get(n))
                                    .copied()
                                    .flatten()
                                    == Some(1)
                            }))
                })
            });
        if is_custom_look {
            for (ctrl, expected) in [
                (Control::ExtendRays, 15.0),
                (Control::ContractRays, 0.0),
                (Control::HoldoutRadius, 1.0),
            ] {
                if let Some(f) = self.place(ctrl) {
                    let matches_expected =
                        |v: &Value| as_number(v).is_some_and(|n| (n - expected).abs() < 1e-4);
                    let now_ok = value(f.id)
                        .or(f.default.as_ref())
                        .is_none_or(matches_expected);
                    let keys_ok = keys.iter().filter(|k| k.id == f.id).all(|k| {
                        k.expression.is_none()
                            && k.keys.iter().all(|kf| matches_expected(&kf.keyframe.value))
                    });
                    if !now_ok || !keys_ok {
                        return false;
                    }
                }
            }
        }

        true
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

    fn slider(id: u32, name: &str, value: f64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: -10000.0,
                valid_max: 10000.0,
                slider_min: 0.0,
                slider_max: 100.0,
                precision: 1,
                integer: false,
                display: "none".into(),
            },
            Some(Value::Float(value)),
        )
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

    fn default_mocha_bytes() -> Vec<u8> {
        vec![0, 0, 0, 1, 58, 203, 204, 16, 0, 0, 0, 0, 58, 203, 204, 16]
    }

    /// Representative `BCC3Rays Textured` schema matching the installed plugin's IDs,
    /// names, groups, typos, and defaults.
    pub fn bcc_rays_plugin() -> EffectDef {
        EffectDef {
            match_name: "BCC3Rays Textured".into(),
            name: "BCC Rays Textured OBSOLETE".into(),
            category: "BCC Obsolete".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(1, "Effect Presets & Docs", ParamKind::Display, None),
                menu(6160553, "Texture Mode", &["On", "View", "Off"], 1),
                slider(6160527, "Texture Amount", 75.0),
                slider(6160528, "Texture Scale", 15.0),
                param(6160545, "Noise Map Texture", ParamKind::GroupStart, None),
                slider(6160534, "Texture Bias", 0.0),
                slider(6160529, "Texture Flow Rate", 35.0),
                param(
                    6160530,
                    "Texture Flow Directon",
                    ParamKind::Angle,
                    Some(Value::Float(90.0)),
                ),
                slider(6160531, "Texture Morph Start", 0.0),
                slider(6160532, "Texture Morph Rate", 25.0),
                slider(6160533, "Texture Radius", 20.0),
                slider(6160536, "Texture Falloff", 10.0),
                menu(6160535, "Downsample", &["Off", "2", "4", "8"], 1),
                param(6160546, "", ParamKind::GroupEnd, None),
                param(6160385, "Light Source", ParamKind::Point, None),
                slider(6160387, "Intensity", 125.0),
                slider(6160395, "Ray Length", 80.0),
                menu(6160494, "Ray Style", &["Detailed", "Fat"], 1),
                menu(
                    6160539,
                    "Look",
                    &["Default", "Custom", "-", "Extended 1", "Tight"],
                    1,
                ),
                param(6160541, "Custom Look", ParamKind::GroupStart, None),
                slider(6160399, "Extend Rays", 15.0),
                slider(6160522, "Contract Rays", 0.0),
                slider(6160402, "Holdout Radius", 1.0),
                param(6160542, "", ParamKind::GroupEnd, None),
                menu(
                    6160411,
                    "Color",
                    &[
                        "Colorize",
                        "Image",
                        "Light Matte",
                        "Inverse Light Matte",
                        "Alpha",
                        "View Source",
                    ],
                    1,
                ),
                param(6160432, "Color Source Layer", ParamKind::Layer, None),
                param(6160413, "Colorize", ParamKind::GroupStart, None),
                menu(6488066, "Color Space", &["RGB", "HSL", "HSV"], 1),
                param(
                    6488067,
                    "Color 1",
                    ParamKind::Color,
                    Some(Value::Color([
                        16.0 / 255.0,
                        16.0 / 255.0,
                        16.0 / 255.0,
                        1.0,
                    ])),
                ),
                param(
                    6492164,
                    "Color 2 On",
                    ParamKind::Checkbox,
                    Some(Value::Bool(true)),
                ),
                param(
                    6492163,
                    "Color 2",
                    ParamKind::Color,
                    Some(Value::Color([
                        128.0 / 255.0,
                        16.0 / 255.0,
                        16.0 / 255.0,
                        1.0,
                    ])),
                ),
                param(
                    6496260,
                    "Color 3 On",
                    ParamKind::Checkbox,
                    Some(Value::Bool(true)),
                ),
                param(
                    6496259,
                    "Color 3",
                    ParamKind::Color,
                    Some(Value::Color([235.0 / 255.0, 60.0 / 255.0, 0.0, 1.0])),
                ),
                param(
                    6500356,
                    "Color 4 On",
                    ParamKind::Checkbox,
                    Some(Value::Bool(true)),
                ),
                param(
                    6500355,
                    "Color 4",
                    ParamKind::Color,
                    Some(Value::Color([
                        235.0 / 255.0,
                        128.0 / 255.0,
                        60.0 / 255.0,
                        1.0,
                    ])),
                ),
                param(
                    6504452,
                    "Color 5 On",
                    ParamKind::Checkbox,
                    Some(Value::Bool(true)),
                ),
                param(
                    6504451,
                    "Color 5",
                    ParamKind::Color,
                    Some(Value::Color([
                        235.0 / 255.0,
                        235.0 / 255.0,
                        128.0 / 255.0,
                        1.0,
                    ])),
                ),
                param(
                    6508547,
                    "Color 6",
                    ParamKind::Color,
                    Some(Value::Color([
                        235.0 / 255.0,
                        235.0 / 255.0,
                        235.0 / 255.0,
                        1.0,
                    ])),
                ),
                slider(6488069, "Black Point", 0.0),
                slider(6488070, "White Point", 100.0),
                slider(6488071, "Squeeze", 0.0),
                menu(
                    6488086,
                    "Loop",
                    &["Off", "Forward Loop", "Back & Forth Loop"],
                    1,
                ),
                slider(6488079, "Loop Count", 1.0),
                slider(6488080, "Gradient Offset", 0.0),
                param(6488075, "Hue", ParamKind::Angle, Some(Value::Float(0.0))),
                slider(6488076, "Saturation", 0.0),
                param(6160414, "", ParamKind::GroupEnd, None),
                menu(
                    6160415,
                    "Apply Mode",
                    &[
                        "Behind",
                        "None",
                        "-",
                        "In Front",
                        "Lighten",
                        "Darken",
                        "Multiply",
                        "Screen",
                        "Difference",
                        "Lighter",
                        "Darker",
                        "Scale Multiply",
                        "Scale Screen",
                        "Difference X 2",
                        "Difference X 4",
                        "Add",
                        "Subtract",
                        "Overlay",
                        "Soft Light",
                        "Hard Light",
                        "Hue",
                        "Saturation",
                        "Color",
                        "Lightness",
                        "Boost Expo 1",
                        "Boost Expo 2",
                        "Boost Eq Power+",
                        "Boost Eq Power Minus",
                        "Boost Bias",
                        "50 50 Mix",
                    ],
                    4,
                ),
                param(6160418, "Composite", ParamKind::GroupStart, None),
                slider(6160444, "Source Threshold", 0.0),
                slider(6160443, "Light Threshold", 0.0),
                slider(6160493, "Source Opacity", 100.0),
                slider(6160417, "Light Opacity", 100.0),
                menu(
                    6160563,
                    "Reduce Flicker",
                    &["Off", "1-2-1", "2-3-2", "1-1-1"],
                    1,
                ),
                slider(6160547, "Mix w Original", 0.0),
                param(6160419, "", ParamKind::GroupEnd, None),
                menu(
                    6160394,
                    "Light From",
                    &[
                        "Luma",
                        "Unmultiplied Luma",
                        "Alpha",
                        "Luma Cartoon Edges",
                        "Alpha Cartoon Edges",
                        "Luma Edges",
                        "Alpha Edges",
                        "Red",
                        "Green",
                        "Blue",
                        "Luma Inverse",
                        "PixelChooser",
                    ],
                    1,
                ),
                param(6160433, "Edges", ParamKind::GroupStart, None),
                slider(6160436, "Thickness/Intensity", 40.0),
                param(6160434, "", ParamKind::GroupEnd, None),
                menu(
                    6160549,
                    "Texture",
                    &[
                        "Off",
                        "Strings",
                        "Contracted Strings",
                        "Shimmer",
                        "Shimmer and Strings",
                        "Shimmer and Contracted Strings",
                    ],
                    1,
                ),
                slider(6160550, "Texture Intensity", 100.0),
                param(6160481, "Texture", ParamKind::GroupStart, None),
                slider(6160483, "Stringiness", 50.0),
                slider(6160486, "Shimmer Intensity", 60.0),
                param(6160482, "", ParamKind::GroupEnd, None),
                slider(6160442, "Expand Source %", 0.0),
                param(
                    11927553,
                    "Motion Tracker / Mocha",
                    ParamKind::GroupStart,
                    None,
                ),
                param(
                    11010125,
                    "Mocha Data0",
                    ParamKind::ArbitraryData,
                    Some(Value::Bytes(default_mocha_bytes().into())),
                ),
                param(
                    11927557,
                    "Show Motion Path",
                    ParamKind::Checkbox,
                    Some(Value::Bool(false)),
                ),
                slider(11927563, "Smooth Motion", 0.0),
                menu(11927558, "Apply", &["None", "Light Source"], 2),
                slider(11927568, "Offset X", 0.0),
                slider(11927573, "Offset Y", 0.0),
                param(11927554, "", ParamKind::GroupEnd, None),
                menu(
                    4196399,
                    "Apply",
                    &["None", "PixelChooser", "Light Source"],
                    1,
                ),
                param(
                    11010050,
                    "PixelChooser / Mocha",
                    ParamKind::GroupStart,
                    None,
                ),
                menu(
                    11010055,
                    "PixelChooser",
                    &["Off", "On", "Mask Unchosen Pixels", "View Matte Source"],
                    1,
                ),
                param(
                    11010153,
                    "View Mask / Matte",
                    ParamKind::Checkbox,
                    Some(Value::Bool(false)),
                ),
                param(11010065, "Mask", ParamKind::GroupStart, None),
                slider(11010057, "PC Mask Intensity", 100.0),
                param(11010066, "", ParamKind::GroupEnd, None),
                param(
                    11010058,
                    "Render Legacy PixelChooser",
                    ParamKind::Checkbox,
                    Some(Value::Bool(false)),
                ),
                param(11010051, "", ParamKind::GroupEnd, None),
                menu(
                    6357025,
                    "Legacy PixelChooser",
                    &[
                        "Off",
                        "On",
                        "View Chosen Pixels",
                        "Mask Unchosen Pixels",
                        "View Matte Source",
                    ],
                    1,
                ),
                slider(6357021, "PC Intensity", 100.0),
                param(6356997, "Point 1", ParamKind::Point, None),
                param(
                    3236,
                    "Enable Beat Reactor",
                    ParamKind::Checkbox,
                    Some(Value::Bool(false)),
                ),
                param(3001, "Beat Reactor", ParamKind::GroupStart, None),
                slider(3011, "Delay (sec)", 0.0),
                param(3002, "", ParamKind::GroupEnd, None),
            ],
            thread_safe: true,
            gpu: false,
        }
    }

    #[test]
    fn maps_textured_rays_and_color_expressions_without_fallback() {
        let def = bcc_rays_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Color 1..6 must never appear in `deciding` so LSColorBinding expressions stay on GPU.
        for color_id in [6488067, 6492163, 6496259, 6500355, 6504451, 6508547] {
            assert!(
                !controls.deciding.contains(&color_id),
                "color param {color_id} must not be in deciding"
            );
        }

        // Typical animated textured rays values + LSColorBinding expressions on all 6 stops.
        let values = vec![
            (6160385, Value::Vec2([1085.27, 1077.37])),
            (6160387, Value::Float(106.0)),
            (6160395, Value::Float(30.0)),
            (6160527, Value::Float(45.0)),
            (6160528, Value::Float(25.0)),
            (11927558, Value::Int(2)), // Mocha group Apply default = Light Source
            (11010125, Value::Bytes(default_mocha_bytes().into())),
            (6488067, Value::Color([0.063, 0.063, 0.063, 0.502])),
            (6492163, Value::Color([1.0, 0.6, 0.2, 0.753])),
            (6496259, Value::Color([1.0, 0.702, 0.4, 0.376])),
            (6500355, Value::Color([1.0, 0.8, 0.6, 0.251])),
            (6504451, Value::Color([1.0, 0.902, 0.8, 0.69])),
            (6508547, Value::Color([0.922, 0.922, 0.922, 0.063])),
        ];
        let color_exprs: Vec<ParameterKeys> =
            [6488067, 6492163, 6496259, 6500355, 6504451, 6508547]
                .into_iter()
                .map(|id| ParameterKeys {
                    id,
                    keys: Vec::new(),
                    spatial: false,
                    expression: Some("// LSColorBinding".into()),
                })
                .collect();
        assert!(controls.draws(&values, &color_exprs));

        // Inactive group tweaks must not trigger false fallback.
        assert!(controls.draws(
            &[
                (6160483, Value::Float(90.0)),  // Strings group while Texture == Off
                (6160550, Value::Float(40.0)),  // Texture Intensity while Texture == Off
                (6160436, Value::Float(80.0)),  // Edges group while Light From == Luma
                (11010057, Value::Float(50.0)), // PixelChooser Mask while PixelChooser == Off
                (6357021, Value::Float(50.0)),  // Legacy PC child while Legacy PC == Off
                (3011, Value::Float(2.0)),      // Beat Reactor child while Beat Reactor == false
                (6160399, Value::Float(40.0)),  // Custom Look Extend Rays while Look == Default
                (6488079, Value::Float(3.0)),   // Loop Count while Loop == Off
            ],
            &[]
        ));
    }

    #[test]
    fn falls_back_on_every_unsupported_mode() {
        let def = bcc_rays_plugin();
        let controls = Controls::of(&def).expect("controls");
        let layer_ref: PrimPath = "/comp/layers/other".parse().unwrap();

        let fallback_cases: &[(&str, Vec<(u32, Value)>)] = &[
            ("PixelChooser On", vec![(11010055, Value::Int(2))]),
            ("View Mask / Matte", vec![(11010153, Value::Bool(true))]),
            (
                "Render Legacy PixelChooser",
                vec![(11010058, Value::Bool(true))],
            ),
            ("Legacy PixelChooser On", vec![(6357025, Value::Int(2))]),
            ("Enable Beat Reactor", vec![(3236, Value::Bool(true))]),
            (
                "Mocha Data0 tracked",
                vec![(11010125, Value::Bytes(vec![1, 2, 3, 4].into()))],
            ),
            ("Motion Tracker Apply", vec![(4196399, Value::Int(3))]),
            ("Show Motion Path", vec![(11927557, Value::Bool(true))]),
            ("Motion Offset X", vec![(11927568, Value::Float(5.0))]),
            ("Texture Strings", vec![(6160549, Value::Int(2))]),
            ("Texture Shimmer", vec![(6160549, Value::Int(4))]),
            ("Reduce Flicker", vec![(6160563, Value::Int(2))]),
            (
                "Color Source Layer",
                vec![(6160432, Value::PrimRef(layer_ref))],
            ),
            ("Color Space HSL", vec![(6488066, Value::Int(2))]),
            ("Colorize Loop", vec![(6488086, Value::Int(2))]),
            ("Colorize Hue", vec![(6488075, Value::Float(15.0))]),
            ("Colorize Saturation", vec![(6488076, Value::Float(20.0))]),
            ("Look Extended 1", vec![(6160539, Value::Int(4))]),
            (
                "Look Custom tweaked Extend",
                vec![(6160539, Value::Int(2)), (6160399, Value::Float(40.0))],
            ),
            ("Ray Style Fat", vec![(6160494, Value::Int(2))]),
            ("Downsample 2", vec![(6160535, Value::Int(2))]),
            ("Texture Bias", vec![(6160534, Value::Float(20.0))]),
            ("Expand Source %", vec![(6160442, Value::Float(10.0))]),
            ("Light From Luma Edges", vec![(6160394, Value::Int(6))]),
            ("Light From Cartoon Edges", vec![(6160394, Value::Int(4))]),
            ("Light From Unmultiplied", vec![(6160394, Value::Int(2))]),
            ("Color Inverse Light Matte", vec![(6160411, Value::Int(4))]),
            ("Apply Mode Difference", vec![(6160415, Value::Int(9))]),
            ("Apply Mode Boost Expo 1", vec![(6160415, Value::Int(25))]),
        ];

        for (label, vals) in fallback_cases {
            assert!(!controls.draws(vals, &[]), "expected fallback for {label}");
        }

        // Look == Custom with default Custom Look values is allowed.
        assert!(controls.draws(&[(6160539, Value::Int(2))], &[]));

        // Animated fallback trigger (e.g., Texture Strings enabled on a later keyframe) rejects from frame 0.
        let anim_strings = ParameterKeys {
            id: 6160549,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Int(2)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[anim_strings]));
    }
}
