//! Where an installed BorisFX `BCC Unsharp Mask` (`BCC3Unsharp Mask`) has its controls,
//! matched by name and group, and whether BAE's GPU implementation draws an effect with
//! what they are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale `.aep`
//! parameter IDs absent from `plugin.params` never trigger fallback.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of `BCC Unsharp Mask` that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Radius,
    Amount,
    Threshold,
    OutputChannels,
    ReduceFlicker,
    MixWithOriginal,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Menu(&'static [(&'static str, i64)]),
}

use Kind::{Menu, Number};

/// Supported top-level unsharp mask controls (matched before `Legacy PixelChooser`).
const CONTROLS: &[(Control, &str, Kind)] = &[
    (Control::Radius, "Radius", Number),
    (Control::Amount, "Amount", Number),
    (Control::Threshold, "Threshold", Number),
    (
        Control::OutputChannels,
        "Output Channels",
        Menu(&[
            ("RGBA", 1),
            ("RGB", 2),
            ("Alpha", 3),
            ("Red", 4),
            ("Green", 5),
            ("Blue", 6),
            ("Red and Green", 7),
            ("Red and Blue", 8),
            ("Green and Blue", 9),
        ]),
    ),
    (
        Control::ReduceFlicker,
        "Reduce Flicker",
        Menu(&[("Off", 1), ("1-2-1", 2), ("2-3-2", 3), ("1-1-1", 4)]),
    ),
    (Control::MixWithOriginal, "Mix with Original", Number),
];

/// Top-level sibling parameters that follow `Legacy PixelChooser` (not wrapped in a
/// `GroupStart`/`GroupEnd` in `BCCUnsharpenMask.aex`) and have no effect while
/// `Legacy PixelChooser == "Off"` and `Render Legacy PixelChooser == false`.
const LEGACY_PC_SIBLINGS: &[&str] = &[
    "PC Intensity",
    "Controls",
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
    "Matte Layer",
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

/// The mapped controls of one installed `BCC Unsharp Mask` version.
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

fn menu_only(options: &[String], allowed: &str) -> Vec<bool> {
    options.iter().map(|opt| opt == allowed).collect()
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like `BCC Unsharp Mask`.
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
            // Inactive Mask / Matte / Mocha child controls (e.g. Mocha Data0, Center,
            // Host Mask Offset, Gradient Start) have no effect while PixelChooser == Off
            // and View Mask / Render Legacy PixelChooser are false.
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

            // Top-level Apply / Apply Mode (if present in other plug-in revisions): must
            // remain at Normal / None.
            if group.is_empty()
                && matches!(p.name.as_str(), "Apply Mode" | "Apply")
                && let ParamKind::Popup { options } = &p.kind
            {
                let allowed = options
                    .iter()
                    .map(|opt| opt == "Normal" || opt == "None")
                    .collect();
                decide.push((p.id, Decides::Menu(allowed)));
                continue;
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
                                    | (Menu(_), ParamKind::Popup { .. })
                            )
                    })
                })
                .flatten();

            let mut numbers = Vec::new();
            match (known, &p.kind) {
                (Some((_, _, Menu(texts))), ParamKind::Popup { options }) => {
                    let here = |text: &String| texts.iter().find(|(t, _)| t == text).map(|t| t.1);
                    numbers = options.iter().map(here).collect();
                    let drawn = numbers.iter().map(Option::is_some).collect();
                    decide.push((p.id, Decides::Menu(drawn)));
                }
                (Some((_, _, Number)), _) => {}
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
        (has(Control::Radius)
            && has(Control::Amount)
            && has(Control::Threshold)
            && has(Control::OutputChannels))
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

    pub fn bcc_unsharp_plugin() -> EffectDef {
        EffectDef {
            match_name: "BCC3Unsharp Mask".into(),
            name: "BCC Unsharp Mask".into(),
            category: "BCC Blur".into(),
            plugin: Some(PluginRef {
                id: "test".into(),
                version: "1.0".into(),
            }),
            params: vec![
                param(1, "Effect Presets & Docs", ParamKind::Display, None),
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
                slider(2, "Radius", 1.0, 0.0, 2000.0),
                slider(3, "Amount", 50.0, 0.0, 2000.0),
                slider(4, "Threshold", 0.0, 0.0, 255.0),
                menu(
                    5,
                    "Output Channels",
                    &[
                        "RGBA",
                        "RGB",
                        "Alpha",
                        "Red",
                        "Green",
                        "Blue",
                        "Red and Green",
                        "Red and Blue",
                        "Green and Blue",
                    ],
                    1,
                ),
                menu(7, "Reduce Flicker", &["Off", "1-2-1", "2-3-2", "1-1-1"], 1),
                slider(6, "Mix with Original", 0.0, -1000.0, 1000.0),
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
                menu(
                    11010112,
                    "Controls",
                    &["Amount", "Threshold", "Amount & Threshold"],
                    3,
                ),
                param(11010065, "Mask", ParamKind::GroupStart, None),
                param(
                    11010125,
                    "Mocha Data0",
                    ParamKind::ArbitraryData,
                    Some(Value::Bytes(vec![0, 0, 0, 1, 58, 203, 204, 16].into())),
                ),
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
                    986,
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
                slider(988, "PC Intensity", 100.0, -10000.0, 10000.0),
                menu(
                    952,
                    "Controls",
                    &["Amount", "Threshold", "Amount & Threshold"],
                    3,
                ),
                param(989, "Mask", ParamKind::Path, None),
                menu(955, "Shape", &["All", "Inside Rectangle"], 1),
                param(
                    956,
                    "Point 1",
                    ParamKind::Point,
                    Some(Value::Vec2([540.0, 540.0])),
                ),
                param(
                    957,
                    "Point 2",
                    ParamKind::Point,
                    Some(Value::Vec2([1026.0, 1026.0])),
                ),
                menu(963, "Channel", &["None", "Luma", "Red"], 1),
                param(964, "Matte Layer", ParamKind::Layer, None),
                check(972, "Invert Matte", false),
            ],
            thread_safe: false,
            gpu: false,
        }
    }

    #[test]
    fn accepts_active_controls_and_ignores_inactive_subcontrols_and_stale_ids() {
        let def = bcc_unsharp_plugin();
        let controls = Controls::of(&def).expect("controls");

        let values = vec![
            (2, Value::Float(12.0)),
            (3, Value::Float(12.0)),
            (4, Value::Float(0.0)),
            (5, Value::Int(1)),
            (6, Value::Float(0.0)),
            (7, Value::Int(1)),
            // Inactive Compare sub-controls:
            (10158083, Value::Float(75.0)),
            (10158084, Value::Float(20.0)),
            // Inactive PixelChooser / Mocha sub-controls (including Mocha Data0 blob):
            (11010125, Value::Bytes(vec![9, 8, 7, 6].into())),
            (11010062, Value::Vec2([1080.0, 1080.0])),
            (11010069, Value::Vec2([1080.0, 1080.0])),
            (11010083, Value::Vec2([1080.0, 1080.0])),
            (11010095, Value::Int(3)),
            // Inactive Legacy PixelChooser trailing siblings:
            (952, Value::Int(1)),
            (956, Value::Vec2([1080.0, 1080.0])),
            (957, Value::Vec2([2052.0, 2052.0])),
            (972, Value::Bool(true)),
            // Stale AEP param ID absent from plugin.params:
            (99999, Value::Int(42)),
        ];
        assert!(controls.draws(&values, &[]));
        assert!(!controls.deciding.contains(&99999));
        // Numeric sliders are never in deciding (animations / expressions run on GPU):
        assert!(!controls.deciding.contains(&2));
        assert!(!controls.deciding.contains(&3));
        assert!(!controls.deciding.contains(&4));
        assert!(!controls.deciding.contains(&6));

        // All 9 Output Channels and all 4 Reduce Flicker modes are accepted:
        for ch in 1..=9 {
            assert!(controls.draws(&[(5, Value::Int(ch))], &[]));
        }
        for rf in 1..=4 {
            assert!(controls.draws(&[(7, Value::Int(rf))], &[]));
        }
    }

    #[test]
    fn falls_back_on_unsupported_modes_and_keyframes() {
        let def = bcc_unsharp_plugin();
        let controls = Controls::of(&def).expect("controls");

        // Compare Mode != Off
        assert!(!controls.draws(&[(10158081, Value::Int(2))], &[]));
        // PixelChooser != Off / View Mask / Render Legacy PixelChooser
        assert!(!controls.draws(&[(11010055, Value::Int(2))], &[]));
        assert!(!controls.draws(&[(11010153, Value::Bool(true))], &[]));
        assert!(!controls.draws(&[(11010058, Value::Bool(true))], &[]));
        // Legacy PixelChooser != Off
        assert!(!controls.draws(&[(986, Value::Int(2))], &[]));

        // Animated Compare Mode triggers fallback from frame 0
        let key = ParameterKeys {
            id: 10158081,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Int(2)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[key]));

        // Expression on PixelChooser triggers fallback
        let expr = ParameterKeys {
            id: 11010055,
            keys: Vec::new(),
            spatial: false,
            expression: Some("2".into()),
        };
        assert!(!controls.draws(&[], &[expr]));

        // Out-of-range / unrecognized Output Channels or Reduce Flicker option falls back
        assert!(!controls.draws(&[(5, Value::Int(10))], &[]));
        assert!(!controls.draws(&[(7, Value::Int(5))], &[]));

        // Unknown param or Apply Mode in another plugin revision falls back when non-default
        let mut extended = def;
        extended
            .params
            .push(slider(2000, "Future Knob", 0.0, 0.0, 100.0));
        extended
            .params
            .push(menu(2001, "Apply Mode", &["Normal", "Screen", "Add"], 1));
        let ext = Controls::of(&extended).expect("extended");
        assert!(ext.draws(&[(2000, Value::Float(0.0)), (2001, Value::Int(1))], &[]));
        assert!(!ext.draws(&[(2000, Value::Float(5.0))], &[]));
        assert!(!ext.draws(&[(2001, Value::Int(2))], &[]));
    }
}
