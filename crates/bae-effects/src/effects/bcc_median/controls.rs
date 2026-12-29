//! Where an installed BorisFX `BCC Median` (`BCC3Median`) has its controls, matched by
//! name and group, and whether BAE's GPU implementation draws an effect with what they
//! are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale `.aep`
//! parameter IDs absent from `plugin.params` never trigger fallback.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// Maximum kernel dimension (in pixels along either axis) handled on the GPU fast path.
/// Covers `1x1` through `11x11` (up to 121 taps, including the default `10x1` and locked
/// `10x10` settings); larger kernels fall back to the plug-in's sliding CPU histogram.
pub(super) const MAX_KERNEL_DIM: i32 = 11;

/// A control of `BCC Median` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Mode,
    Channel,
    PreserveAlpha,
    LockWidth,
    MedianLength,
    MedianWidth,
    MedianLevel,
    MixWithOriginal,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Switch,
    Menu(&'static [(&'static str, i64)]),
}

use Kind::{Menu, Number, Switch};

/// Supported top-level median controls (matched before Legacy PixelChooser).
const CONTROLS: &[(Control, &str, Kind)] = &[
    (
        Control::Mode,
        "Mode",
        Menu(&[("Pixel Selected by Channel", 2), ("A R G B Separately", 3)]),
    ),
    (
        Control::Channel,
        "Channel",
        Menu(&[
            ("Luminance", 1),
            ("Lightness", 2),
            ("Red", 7),
            ("Green", 8),
            ("Blue", 9),
        ]),
    ),
    (Control::PreserveAlpha, "Preserve Alpha", Switch),
    (Control::LockWidth, "Lock Width to Length", Switch),
    (Control::MedianLength, "Median Length", Number),
    (Control::MedianWidth, "Median Width", Number),
    (Control::MedianLevel, "Median Level", Number),
    (Control::MixWithOriginal, "Mix with Original", Number),
];

/// Top-level sibling parameters that follow `Legacy PixelChooser` (not wrapped in a
/// `GroupStart`/`GroupEnd` in `BCCMedian.aex`) and have no effect while
/// `Legacy PixelChooser == "Off"` and `Render Legacy PixelChooser == false`.
const LEGACY_PC_SIBLINGS: &[&str] = &[
    "PC Intensity",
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
    /// Allowed 1-based menu indices (by choice label).
    Menu(Vec<bool>),
    /// Must remain zero / `false`.
    Off,
    /// Unknown or unsupported parameter: must remain at its default.
    Stays(Option<Value>),
}

#[derive(Debug)]
struct Found {
    control: Control,
    id: u32,
    default: Option<Value>,
    numbers: Vec<Option<i64>>,
}

/// The mapped controls of one installed `BCC Median` version.
#[derive(Debug)]
pub(super) struct Controls {
    found: Vec<Found>,
    decide: Vec<(u32, Decides)>,
    /// Parameter IDs whose keyframes and expressions must be inspected before aliasing.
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

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Int(i) => Some(*i != 0),
        Value::Float(f) => Some(f.abs() > 1e-6),
        _ => None,
    }
}

fn menu_only(options: &[String], allowed: &str) -> Vec<bool> {
    options.iter().map(|opt| opt == allowed).collect()
}

fn dim_in_range(value: &Value) -> bool {
    as_number(value).is_some_and(|v| {
        v.is_finite() && (1.0 - 1e-6..=f64::from(MAX_KERNEL_DIM) + 1e-6).contains(&v)
    })
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like `BCC Median`.
    pub fn of(plugin: &EffectDef) -> Option<Self> {
        let mut found: Vec<Found> = Vec::new();
        let mut decide: Vec<(u32, Decides)> = Vec::new();
        let mut groups: Vec<&str> = Vec::new();
        let mut seen_legacy_pc = false;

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
            let in_pixel_chooser = groups.iter().any(|g| {
                *g == "PixelChooser / Mocha"
                    || *g == "Pixel Chooser / Mocha"
                    || *g == "PixelChooser"
            });

            // Inside PixelChooser / Mocha: only the switches that can enable it matter.
            // Inactive Mask / Matte / Mocha child controls (e.g. Center, Host Mask Offset,
            // Gradient Start) have no effect while PixelChooser == Off and View Mask == false.
            if in_pixel_chooser {
                match (p.name.as_str(), &p.kind) {
                    ("PixelChooser", ParamKind::Popup { options }) => {
                        decide.push((p.id, Decides::Menu(menu_only(options, "Off"))));
                    }
                    ("View Mask / Matte" | "Render Legacy PixelChooser", ParamKind::Checkbox) => {
                        decide.push((p.id, Decides::Off));
                    }
                    _ => {}
                }
                continue;
            }

            // Compare group: only `Compare Mode` matters while it stays `Off`.
            if group == "Compare" || group == "Compare Mode" {
                if p.name == "Compare Mode"
                    && let ParamKind::Popup { options } = &p.kind
                {
                    decide.push((p.id, Decides::Menu(menu_only(options, "Off"))));
                }
                continue;
            }

            // Top-level Legacy PixelChooser and its ungrouped trailing controls.
            if group.is_empty() && p.name == "Legacy PixelChooser" {
                if let ParamKind::Popup { options } = &p.kind {
                    decide.push((p.id, Decides::Menu(menu_only(options, "Off"))));
                    seen_legacy_pc = true;
                } else {
                    decide.push((p.id, Decides::Stays(p.default.clone())));
                }
                continue;
            }
            if group.is_empty() && seen_legacy_pc && LEGACY_PC_SIBLINGS.contains(&p.name.as_str()) {
                continue;
            }

            // Top-level switches/modes that must stay at their supported default.
            if group.is_empty() {
                match (p.name.as_str(), &p.kind) {
                    ("Median Angle", ParamKind::Angle | ParamKind::Slider { .. })
                    | ("Enable Fractional Radius", ParamKind::Checkbox)
                    | ("Softness", ParamKind::Slider { .. }) => {
                        decide.push((p.id, Decides::Off));
                        continue;
                    }
                    ("Compositing" | "Apply", ParamKind::Popup { options }) => {
                        decide.push((p.id, Decides::Menu(menu_only(options, "None"))));
                        continue;
                    }
                    _ => {}
                }
            }

            let known = group
                .is_empty()
                .then(|| {
                    CONTROLS.iter().find(|(control, name, kind)| {
                        *name == p.name
                            && found.iter().all(|f| f.control != *control)
                            && matches!(
                                (kind, &p.kind),
                                (Number, ParamKind::Slider { .. } | ParamKind::Angle)
                                    | (Switch, ParamKind::Checkbox)
                                    | (Menu(_), ParamKind::Popup { .. })
                            )
                    })
                })
                .flatten();

            let mut numbers = Vec::new();
            match (known, &p.kind) {
                (Some((control, _, Menu(texts))), ParamKind::Popup { options }) => {
                    let here = |text: &String| texts.iter().find(|(t, _)| t == text).map(|t| t.1);
                    numbers = options.iter().map(here).collect();
                    // `Mode` always decides; `Channel` is checked conditionally in `draws`
                    // because it is ignored when `Mode == A R G B Separately`.
                    if *control == Control::Mode {
                        let drawn = numbers.iter().map(Option::is_some).collect();
                        decide.push((p.id, Decides::Menu(drawn)));
                    }
                }
                (Some((_, _, Number | Switch)), _) => {}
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
        (has(Control::Mode)
            && has(Control::Channel)
            && has(Control::MedianLength)
            && has(Control::MedianWidth)
            && has(Control::LockWidth)
            && has(Control::MedianLevel))
        .then(|| {
            let mut deciding: Vec<u32> = decide.iter().map(|d| d.0).collect();
            for ctrl in [
                Control::Mode,
                Control::Channel,
                Control::LockWidth,
                Control::MedianLength,
                Control::MedianWidth,
            ] {
                if let Some(f) = found.iter().find(|f| f.control == ctrl)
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

        let lookup = |id| values.iter().find(|(k, _)| *k == id).map(|(_, v)| v);

        // `Median Length` must stay within the GPU fast-path cap on every frame.
        if let Some(len) = self.place(Control::MedianLength) {
            let now_ok = lookup(len.id)
                .or(len.default.as_ref())
                .is_none_or(dim_in_range);
            let keys_ok = keys.iter().filter(|k| k.id == len.id).all(|k| {
                k.expression.is_none() && k.keys.iter().all(|kf| dim_in_range(&kf.keyframe.value))
            });
            if !now_ok || !keys_ok {
                return false;
            }
        }

        // `Median Width` only matters if `Lock Width to Length` can ever be `false`.
        let always_locked = self.place(Control::LockWidth).is_some_and(|lock| {
            let now_locked = lookup(lock.id)
                .or(lock.default.as_ref())
                .and_then(as_bool)
                .unwrap_or(false);
            let keys_locked = keys.iter().filter(|k| k.id == lock.id).all(|k| {
                k.expression.is_none()
                    && k.keys
                        .iter()
                        .all(|kf| as_bool(&kf.keyframe.value).unwrap_or(false))
            });
            now_locked && keys_locked
        });
        if !always_locked && let Some(wid) = self.place(Control::MedianWidth) {
            let now_ok = lookup(wid.id)
                .or(wid.default.as_ref())
                .is_none_or(dim_in_range);
            let keys_ok = keys.iter().filter(|k| k.id == wid.id).all(|k| {
                k.expression.is_none() && k.keys.iter().all(|kf| dim_in_range(&kf.keyframe.value))
            });
            if !now_ok || !keys_ok {
                return false;
            }
        }

        // `Channel` only matters if `Mode` can ever be `Pixel Selected by Channel` (2).
        let uses_channel = self.choice(Control::Mode, lookup) != Some(3)
            || self.place(Control::Mode).is_some_and(|m| {
                keys.iter().any(|k| {
                    k.id == m.id
                        && (k.expression.is_some()
                            || k.keys.iter().any(|kf| {
                                chosen(&kf.keyframe.value)
                                    .and_then(|n| m.numbers.get(n))
                                    .copied()
                                    .flatten()
                                    != Some(3)
                            }))
                })
            });
        if uses_channel && let Some(chan) = self.place(Control::Channel) {
            let valid_chan = |v: &Value| {
                chosen(v)
                    .and_then(|n| chan.numbers.get(n))
                    .copied()
                    .flatten()
                    .is_some()
            };
            let now_ok = lookup(chan.id)
                .or(chan.default.as_ref())
                .is_some_and(valid_chan);
            let keys_ok = keys.iter().filter(|k| k.id == chan.id).all(|k| {
                k.expression.is_none() && k.keys.iter().all(|kf| valid_chan(&kf.keyframe.value))
            });
            if !now_ok || !keys_ok {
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

    fn slider(id: u32, name: &str, value: f64, min: f64, max: f64) -> EffectParamDef {
        param(
            id,
            name,
            ParamKind::Slider {
                valid_min: min,
                valid_max: max,
                slider_min: min,
                slider_max: max,
                precision: 1,
                integer: false,
                display: "none".into(),
            },
            Some(Value::Float(value)),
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

    pub fn bcc_median_plugin() -> EffectDef {
        EffectDef {
            match_name: "BCC3Median".into(),
            name: "BCC Median".into(),
            category: "BCC Art Looks".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(1, "BCC Median", ParamKind::Display, None),
                param(10158085, "Compare", ParamKind::GroupStart, None),
                menu(
                    10158081,
                    "Compare Mode",
                    &[
                        "Off",
                        "Side By Side",
                        "Compare",
                        "Compare with Below",
                        "Compare with Layer",
                    ],
                    1,
                ),
                slider(10158083, "Wipe/Slide", 50.0, 0.0, 100.0),
                slider(10158084, "Right Offset", 0.0, -100.0, 100.0),
                param(10158087, "Host Layer", ParamKind::Layer, None),
                param(10158086, "", ParamKind::GroupEnd, None),
                menu(
                    852,
                    "Mode",
                    &[
                        "Selected Channel Only",
                        "Pixel Selected by Channel",
                        "A R G B Separately",
                        "Most Common Pixel",
                    ],
                    2,
                ),
                menu(
                    851,
                    "Channel",
                    &[
                        "Luminance",
                        "Lightness",
                        "Brightness",
                        "Hue",
                        "Saturation",
                        "Alpha",
                        "Red",
                        "Green",
                        "Blue",
                    ],
                    1,
                ),
                check(803, "Preserve Alpha", true),
                check(854, "Lock Width to Length", false),
                slider(801, "Median Length", 10.0, 1.0, 100.0),
                slider(806, "Median Width", 1.0, 1.0, 100.0),
                param(
                    805,
                    "Median Angle",
                    ParamKind::Angle,
                    Some(Value::Float(0.0)),
                ),
                check(804, "Enable Fractional Radius", false),
                slider(802, "Median Level", 50.0, 0.0, 100.0),
                slider(807, "Softness", 0.0, 0.0, 1000.0),
                menu(
                    853,
                    "Compositing",
                    &["Under", "Over", "None", "Separator", "Lighten", "Screen"],
                    3,
                ),
                slider(520, "Mix with Original", 0.0, 0.0, 100.0),
                menu(4196399, "Apply", &["None", "PixelChooser"], 1),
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
                check(11010153, "View Mask / Matte", false),
                param(11010065, "Mask", ParamKind::GroupStart, None),
                param(
                    11010062,
                    "Host Mask Offset",
                    ParamKind::Point,
                    Some(Value::Vec2([540.0, 540.0])),
                ),
                param(
                    11010069,
                    "Center",
                    ParamKind::Point,
                    Some(Value::Vec2([540.0, 540.0])),
                ),
                param(
                    11010083,
                    "Gradient Start",
                    ParamKind::Point,
                    Some(Value::Vec2([540.0, 540.0])),
                ),
                param(11010066, "", ParamKind::GroupEnd, None),
                param(11010093, "Matte", ParamKind::GroupStart, None),
                menu(
                    11010095,
                    "Channel",
                    &["None", "Luma", "Red", "Green", "Blue", "Alpha", "Key"],
                    1,
                ),
                param(11010094, "", ParamKind::GroupEnd, None),
                check(11010058, "Render Legacy PixelChooser", false),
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
                slider(6357021, "PC Intensity", 100.0, -10000.0, 10000.0),
                param(6357027, "Mask", ParamKind::Path, None),
                menu(6356996, "Shape", &["All", "Inside Rectangle"], 1),
                param(
                    6356997,
                    "Point 1",
                    ParamKind::Point,
                    Some(Value::Vec2([540.0, 540.0])),
                ),
                param(
                    6356999,
                    "Point 2",
                    ParamKind::Point,
                    Some(Value::Vec2([1026.0, 1026.0])),
                ),
                menu(6357008, "Channel", &["None", "Luma", "Red"], 1),
                check(6357017, "Invert Matte", false),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn accepts_locked_square_and_ignores_inactive_pixel_chooser_and_stale_ids() {
        let def = bcc_median_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Locked square settings (L=2, W=5, Lock=true) + inactive PixelChooser & Legacy PC points.
        let locked = vec![
            (801, Value::Float(2.0)),
            (806, Value::Float(5.0)),
            (854, Value::Bool(true)),
            (11010062, Value::Vec2([1080.0, 1080.0])),
            (11010069, Value::Vec2([1080.0, 1080.0])),
            (11010083, Value::Vec2([1080.0, 1080.0])),
            (6356997, Value::Vec2([1080.0, 1080.0])),
            (6356999, Value::Vec2([2052.0, 2052.0])),
            // Inactive Compare Wipe
            (10158083, Value::Float(75.0)),
            // Stale AEP param ID not in plugin.params
            (99999, Value::Int(42)),
        ];
        assert!(controls.draws(&locked, &[]));
        assert!(!controls.deciding.contains(&99999));

        // Lock=true ignores large Median Width (> MAX_KERNEL_DIM).
        assert!(controls.draws(
            &[
                (801, Value::Float(5.0)),
                (806, Value::Float(50.0)),
                (854, Value::Bool(true)),
            ],
            &[]
        ));

        // Mode = A R G B Separately ignores unsupported Channel choice.
        assert!(controls.draws(&[(852, Value::Int(3)), (851, Value::Int(4))], &[]));
    }

    #[test]
    fn falls_back_on_unsupported_modes_radii_and_keyframes() {
        let def = bcc_median_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Compare Mode != Off
        assert!(!controls.draws(&[(10158081, Value::Int(2))], &[]));
        // PixelChooser != Off / View Mask / Render Legacy PC
        assert!(!controls.draws(&[(11010055, Value::Int(2))], &[]));
        assert!(!controls.draws(&[(11010153, Value::Bool(true))], &[]));
        assert!(!controls.draws(&[(11010058, Value::Bool(true))], &[]));
        // Apply == PixelChooser
        assert!(!controls.draws(&[(4196399, Value::Int(2))], &[]));
        // Legacy PixelChooser != Off
        assert!(!controls.draws(&[(6357025, Value::Int(2))], &[]));
        // Unsupported Mode: Selected Channel Only (1) and Most Common Pixel (4)
        assert!(!controls.draws(&[(852, Value::Int(1))], &[]));
        assert!(!controls.draws(&[(852, Value::Int(4))], &[]));
        // Unsupported Channel under Mode = Pixel Selected by Channel
        for ch in [3, 4, 5, 6] {
            assert!(!controls.draws(&[(851, Value::Int(ch))], &[]));
        }
        for ch in [1, 2, 7, 8, 9] {
            assert!(controls.draws(&[(851, Value::Int(ch))], &[]));
        }
        // Median Angle != 0, Fractional Radius == true, Softness > 0, Compositing != None
        assert!(!controls.draws(&[(805, Value::Float(15.0))], &[]));
        assert!(!controls.draws(&[(804, Value::Bool(true))], &[]));
        assert!(!controls.draws(&[(807, Value::Float(1.0))], &[]));
        assert!(!controls.draws(&[(853, Value::Int(6))], &[]));

        // Radius cap: <= 11 passes, > 11 falls back
        assert!(controls.draws(&[(801, Value::Float(11.0)), (854, Value::Bool(true))], &[]));
        assert!(!controls.draws(&[(801, Value::Float(12.0)), (854, Value::Bool(true))], &[]));
        assert!(!controls.draws(
            &[
                (801, Value::Float(5.0)),
                (806, Value::Float(12.0)),
                (854, Value::Bool(false)),
            ],
            &[]
        ));

        // Animated Median Length crossing cap triggers fallback from frame 0
        let big_len = ParameterKeys {
            id: 801,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Float(15.0)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[(801, Value::Float(5.0))], &[big_len]));

        // Expression on Median Angle triggers fallback
        let angle_expr = ParameterKeys {
            id: 805,
            keys: Vec::new(),
            spatial: false,
            expression: Some("time * 10".into()),
        };
        assert!(!controls.draws(&[], &[angle_expr]));

        // Unknown param in newer plug-in version falls back if non-default
        let mut extended = def;
        extended
            .params
            .push(slider(9999, "Future Knob", 0.0, 0.0, 100.0));
        let ext = Controls::of(&extended).expect("extended");
        assert!(ext.draws(&[(9999, Value::Float(0.0))], &[]));
        assert!(!ext.draws(&[(9999, Value::Float(1.0))], &[]));
    }
}
