//! Where an installed Trapcode Shine has the controls of the rays, found by name and
//! group, and whether BAE draws an effect with what they are set to.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of Shine that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Threshold,
    UseMask,
    MaskRadius,
    MaskFeather,
    SourcePoint,
    SourcePointType,
    RayLength,
    BoostLight,
    Colorize,
    BaseOn,
    Highlights,
    MidHigh,
    Midtones,
    MidLow,
    Shadows,
    SourceOpacity,
    ShineOpacity,
    BlendMode,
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

const CONTROLS: &[(Control, &str, Kind)] = &[
    (Control::Threshold, "Threshold", Number),
    (Control::UseMask, "Use Mask", Switch),
    (Control::MaskRadius, "Mask Radius", Number),
    (Control::MaskFeather, "Mask Feather", Number),
    (Control::SourcePoint, "Source Point", Point),
    (
        Control::SourcePointType,
        "Source Point Type",
        Menu(&[("2D", 0)]),
    ),
    (Control::RayLength, "Ray Length", Number),
    (Control::BoostLight, "Boost Light", Number),
    (
        Control::Colorize,
        "Colorize...",
        Menu(&[
            ("None", 0),
            ("One Color", 1),
            ("3-Color Gradient", 2),
            ("5-Color Gradient", 3),
        ]),
    ),
    (
        Control::BaseOn,
        "Base On...",
        Menu(&[
            ("Lightness", 0),
            ("Luminance", 1),
            ("Alpha", 2),
            ("Red", 4),
            ("Green", 5),
            ("Blue", 6),
        ]),
    ),
    (Control::Highlights, "Highlights", Color),
    (Control::MidHigh, "Mid High", Color),
    (Control::Midtones, "Midtones", Color),
    (Control::MidLow, "Mid Low", Color),
    (Control::Shadows, "Shadows", Color),
    (Control::SourceOpacity, "Source Opacity", Number),
    (Control::ShineOpacity, "Shine Opacity", Number),
    (
        Control::BlendMode,
        "Blend Mode",
        Menu(&[
            ("None", 0),
            ("Normal", 1),
            ("Add", 2),
            ("Multiply", 3),
            ("Screen", 4),
            ("Overlay", 5),
            ("Soft Light", 6),
            ("Hard Light", 7),
            ("Darken", 8),
            ("Lighten", 9),
            ("Behind", 10),
        ]),
    ),
];

/// Controls that have no effect when the deciding switches (`Source Point Type`,
/// `Shimmer -> Amount`, `Fractal Noise -> Enable`, `Base On...`) leave those features off.
const NO_MATTER_TOP: &[&str] = &["Source Point Name", "Edge Thickness"];

/// A control that decides whether BAE draws the effect.
#[derive(Clone, Debug)]
enum Decides {
    /// By the text chosen: which menu indices BAE draws.
    Menu(Vec<bool>),
    /// Must remain at zero/false (e.g. `Shimmer -> Amount`, `Fractal Noise -> Enable`).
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

/// The mapped controls of one installed Trapcode Shine version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// The parameter ids in `decide` (whose keyframes/expressions must be checked).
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

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like Trapcode Shine.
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
            // Shimmer: Amount == 0 disables the entire group.
            if group == "Shimmer" {
                if p.name == "Amount" {
                    decide.push((p.id, Decides::Off));
                }
                continue;
            }
            // Fractal Noise: Enable == false disables the entire group.
            if group == "Fractal Noise" {
                if p.name == "Enable" {
                    decide.push((p.id, Decides::Off));
                }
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
                            | (Switch, ParamKind::Checkbox)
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
                (Some((_, _, Number | Point | Switch | Color)), _) => {}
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
        (has(Control::SourcePoint)
            && has(Control::RayLength)
            && has(Control::Colorize)
            && has(Control::BlendMode))
        .then(|| {
            let mut deciding: Vec<u32> = decide.iter().map(|d| d.0).collect();
            if let Some(boost) = found.iter().find(|f| f.control == Control::BoostLight)
                && !deciding.contains(&boost.id)
            {
                deciding.push(boost.id);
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
        // Colorize = None with Boost Light > 0 uses a separate 8/16-bit highlight-lift
        // curve; leave that combination to the plug-in.
        let value = |id| values.iter().find(|(k, _)| *k == id).map(|(_, v)| v);
        let is_none_colorize = self.choice(Control::Colorize, value) == Some(0)
            || self.place(Control::Colorize).is_some_and(|c| {
                keys.iter().any(|k| {
                    k.id == c.id
                        && (k.expression.is_some()
                            || k.keys.iter().any(|kf| {
                                chosen(&kf.keyframe.value)
                                    .and_then(|n| c.numbers.get(n))
                                    .copied()
                                    .flatten()
                                    == Some(0)
                            }))
                })
            });
        if is_none_colorize && let Some(boost) = self.place(Control::BoostLight) {
            let zero = |v: &Value| as_number(v).is_some_and(|n| n.abs() < 1e-6);
            let now_zero = value(boost.id).or(boost.default.as_ref()).is_none_or(zero);
            let keys_zero = keys.iter().filter(|k| k.id == boost.id).all(|k| {
                k.expression.is_none() && k.keys.iter().all(|kf| zero(&kf.keyframe.value))
            });
            if !now_zero || !keys_zero {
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
                valid_min: 0.0,
                valid_max: 100.0,
                slider_min: 0.0,
                slider_max: 10.0,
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

    pub fn shine_plugin() -> EffectDef {
        EffectDef {
            match_name: "tc Shine".into(),
            name: "Shine".into(),
            category: "RG Blurs and Glows".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(19, "Pre-Process", ParamKind::GroupStart, None),
                slider(14, "Threshold", 0.0),
                param(
                    20,
                    "Use Mask",
                    ParamKind::Checkbox,
                    Some(Value::Bool(false)),
                ),
                slider(21, "Mask Radius", 100.0),
                slider(22, "Mask Feather", 50.0),
                param(23, "", ParamKind::GroupEnd, None),
                param(1, "Source Point", ParamKind::Point, None),
                menu(55, "Source Point Type", &["2D", "3D Light"], 1),
                menu(56, "Source Point Name", &["Shine", "A Light"], 1),
                slider(2, "Ray Length", 4.0),
                param(24, "Shimmer", ParamKind::GroupStart, None),
                slider(15, "Amount", 0.0),
                slider(25, "Detail", 10.0),
                param(28, "", ParamKind::GroupEnd, None),
                slider(3, "Boost Light", 0.0),
                param(4, "Colorize", ParamKind::GroupStart, None),
                menu(
                    5,
                    "Colorize...",
                    &[
                        "None",
                        "-",
                        "One Color",
                        "3-Color Gradient",
                        "5-Color Gradient",
                        "-",
                        "Fire",
                    ],
                    4,
                ),
                menu(
                    6,
                    "Base On...",
                    &[
                        "Lightness",
                        "Luminance",
                        "-",
                        "Alpha",
                        "Alpha Edges",
                        "Red",
                        "Green",
                        "Blue",
                    ],
                    1,
                ),
                param(
                    7,
                    "Highlights",
                    ParamKind::Color,
                    Some(Value::Color([1.0; 4])),
                ),
                param(
                    32,
                    "Mid High",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 0.8, 0.0, 1.0])),
                ),
                param(
                    17,
                    "Midtones",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 0.65, 0.0, 1.0])),
                ),
                param(
                    33,
                    "Mid Low",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 0.4, 0.0, 1.0])),
                ),
                param(
                    18,
                    "Shadows",
                    ParamKind::Color,
                    Some(Value::Color([1.0, 0.0, 0.0, 1.0])),
                ),
                slider(8, "Edge Thickness", 1.0),
                param(9, "", ParamKind::GroupEnd, None),
                param(37, "Fractal Noise", ParamKind::GroupStart, None),
                param(38, "Enable", ParamKind::Checkbox, Some(Value::Bool(false))),
                slider(39, "Opacity", 50.0),
                param(54, "", ParamKind::GroupEnd, None),
                slider(10, "Source Opacity", 100.0),
                slider(11, "Shine Opacity", 100.0),
                menu(
                    12,
                    "Blend Mode",
                    &[
                        "None",
                        "Normal",
                        "-",
                        "Add",
                        "Multiply",
                        "Screen",
                        "Overlay",
                        "Soft Light",
                        "Hard Light",
                        "-",
                        "Color Dodge",
                        "-",
                        "Darken",
                        "Lighten",
                        "-",
                        "Behind",
                    ],
                    6,
                ),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn maps_controls_and_falls_back_for_unsupported_modes() {
        let def = shine_plugin();
        let controls = Controls::of(&def).expect("controls");
        // Default 3-Color Gradient, 2D, Shimmer=0, Fractal Noise=false, Screen -> drawn by BAE.
        assert!(controls.draws(&[], &[]));
        // Supported One Color + Midtones expression (Midtones is not in deciding!).
        assert!(controls.draws(
            &[
                (5, Value::Int(3)),
                (2, Value::Float(3.4)),
                (3, Value::Float(3.3))
            ],
            &[]
        ));
        assert!(!controls.deciding.contains(&17));
        // Shimmer Amount > 0 -> plugin draws.
        assert!(!controls.draws(&[(15, Value::Float(5.0))], &[]));
        // Shimmer Detail changed while Amount == 0 -> still drawn by BAE.
        assert!(controls.draws(&[(25, Value::Float(50.0))], &[]));
        // Fractal Noise Enable == true -> plugin draws.
        assert!(!controls.draws(&[(38, Value::Bool(true))], &[]));
        // Fractal Noise Opacity changed while Enable == false -> still drawn by BAE.
        assert!(controls.draws(&[(39, Value::Float(80.0))], &[]));
        // 3D Light -> plugin draws.
        assert!(!controls.draws(&[(55, Value::Int(2))], &[]));
        // Preset Colorize "Fire" -> plugin draws.
        assert!(!controls.draws(&[(5, Value::Int(7))], &[]));
        // Base On "Alpha Edges" -> plugin draws.
        assert!(!controls.draws(&[(6, Value::Int(5))], &[]));
        // Blend Mode "Color Dodge" -> plugin draws.
        assert!(!controls.draws(&[(12, Value::Int(11))], &[]));
        // Colorize = None with Boost Light == 0 -> BAE draws; with Boost Light > 0 -> plugin draws.
        assert!(controls.draws(&[(5, Value::Int(1)), (3, Value::Float(0.0))], &[]));
        assert!(!controls.draws(&[(5, Value::Int(1)), (3, Value::Float(2.0))], &[]));
        // Expression on Boost Light: allowed for One Color, falls back for Colorize = None.
        let boost_expr = ParameterKeys {
            id: 3,
            keys: Vec::new(),
            spatial: false,
            expression: Some("time * 2".into()),
        };
        assert!(controls.draws(&[(5, Value::Int(3))], std::slice::from_ref(&boost_expr)));
        assert!(!controls.draws(&[(5, Value::Int(1))], &[boost_expr]));
        // Animated Shimmer Amount -> plugin draws from frame 0.
        let key = ParameterKeys {
            id: 15,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Float(1.0)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[key]));
    }
}
