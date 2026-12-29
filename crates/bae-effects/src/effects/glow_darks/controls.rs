//! Where an installed BCC+ Glow Darks (`BCC_GLOWDARKS`) has the controls of its
//! dark-matte extraction, blur, and composite, found by name and group, and whether
//! BAE draws an effect with what they are set to.
//!
//! Only parameters declared by the installed `plugin.params` are inspected; stale
//! `.aep` parameter IDs absent from `plugin.params` (such as legacy FX-Editor IDs
//! serialized by older Continuum versions) never trigger fallback.

use bae_model::{EffectDef, ParamKind, Value};
use bae_render::effect::ParameterKeys;

/// A control of BCC+ Glow Darks that BAE reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    View,
    Amount,
    BlurX,
    BlurY,
    BlurGang,
    MattePosition,
    MatteRange,
    MatteBlur,
    MixWithOriginal,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Number,
    Switch,
    Menu,
}

use Kind::{Menu, Number, Switch};

/// `(control, group, name, kind)` — group `""` matches top-level controls.
const CONTROLS: &[(Control, &str, &str, Kind)] = &[
    (Control::View, "", "View", Menu),
    (Control::Amount, "Glow", "Amount", Number),
    (Control::BlurX, "Glow", "Blur X", Number),
    (Control::BlurY, "Glow", "Blur Y", Number),
    (Control::BlurGang, "Glow", "Blur - Gang", Switch),
    (Control::MattePosition, "Matte", "Position", Number),
    (Control::MatteRange, "Matte", "Range", Number),
    (Control::MatteBlur, "Matte", "Blur", Number),
    (Control::MixWithOriginal, "", "Mix with Original", Number),
];

/// Top-level parameters that do not affect the rendered pixels.
const NO_MATTER_TOP: &[&str] = &["GPU Rendering"];

/// Canonical `View` choice values returned by [`Controls::choice`].
pub(super) const VIEW_OUTPUT: i64 = 1;
pub(super) const VIEW_MATTE: i64 = 2;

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
    /// For menu controls: maps 0-based choice index to canonical choice value (0 = unsupported).
    choices: Vec<i64>,
}

/// The mapped controls of one installed BCC+ Glow Darks version.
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
            "Matte" => VIEW_MATTE,
            _ => 0,
        })
        .collect()
}

impl Controls {
    /// Maps the controls of `plugin`; `None` if it does not look like BCC+ Glow Darks.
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

            // Mocha Mask and Track > Premultiplied: the GPU filter matches the default
            // `true`; fall back cleanly if unchecked.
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
                    _ => Vec::new(),
                };
                found.push(Found {
                    control: *control,
                    id: p.id,
                    default: p.default.clone(),
                    choices,
                });
            } else {
                // Includes all 10 Color Correct sliders (must stay 0), Mocha Project Data,
                // and any unknown future parameters.
                decide.push((p.id, Decides::Stays(p.default.clone())));
            }
        }

        let has = |c| found.iter().any(|f| f.control == c);
        (has(Control::Amount)
            && has(Control::BlurX)
            && has(Control::BlurY)
            && has(Control::BlurGang)
            && has(Control::MattePosition)
            && has(Control::MatteRange)
            && has(Control::MatteBlur))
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

    pub fn glow_darks_plugin() -> EffectDef {
        let mocha_default = b"MOCHA001\0\0\0\0\0\0\0\0MOCHZ001".to_vec();
        EffectDef {
            match_name: "BCC_GLOWDARKS".into(),
            name: " BCC+Glow Darks".into(),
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
                menu(3, "View", &["Output", "Matte"], 1),
                param(1000, "Glow", ParamKind::GroupStart, None),
                slider(1001, "Amount", 100.0, 0.0, 100.0),
                slider(1002, "Blur X", 100.0, 0.0, 300.0),
                slider(1003, "Blur Y", 100.0, 0.0, 300.0),
                check(1004, "Blur - Gang", true),
                param(1005, "", ParamKind::GroupEnd, None),
                param(1006, "Color Correct", ParamKind::GroupStart, None),
                slider(1007, "Hue", 0.0, -360.0, 360.0),
                slider(1008, "Saturation", 0.0, -100.0, 200.0),
                slider(1009, "Brightness", 0.0, -100.0, 100.0),
                slider(1010, "Contrast", 0.0, -100.0, 100.0),
                slider(1011, "Gamma", 0.0, -100.0, 100.0),
                slider(1012, "Temperature", 0.0, -200.0, 200.0),
                slider(1013, "Cyan/Magenta", 0.0, -200.0, 200.0),
                slider(1014, "Red", 0.0, -100.0, 100.0),
                slider(1015, "Green", 0.0, -100.0, 100.0),
                slider(1016, "Blue", 0.0, -100.0, 100.0),
                param(1017, "", ParamKind::GroupEnd, None),
                param(1018, "Matte", ParamKind::GroupStart, None),
                slider(1019, "Position", 0.0, 0.0, 100.0),
                slider(1020, "Range", 40.0, 0.0, 100.0),
                slider(1021, "Blur", 0.0, 0.0, 300.0),
                param(1022, "", ParamKind::GroupEnd, None),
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
    fn accepts_active_controls_with_stale_aep_ids_and_inactive_subcontrols() {
        let def = glow_darks_plugin();
        let controls = Controls::of(&def).expect("controls");

        let values = vec![
            (3, Value::Int(1)),
            (1001, Value::Float(30.0)),
            (1002, Value::Float(100.0)),
            (1003, Value::Float(20.0)),
            (1004, Value::Bool(false)),
            (1019, Value::Float(25.0)),
            (1020, Value::Float(50.0)),
            (1021, Value::Float(20.0)),
            (16, Value::Float(50.0)),
            // Modified while Compare Mode == Off:
            (9002, Value::Float(25.0)),
            (9006, Value::Float(15.0)),
            // Modified while PixelChooser == Off (pixel-space center points saved by host):
            (121, Value::Vec2([1080.0, 1080.0])),
            (132, Value::Vec2([1080.0, 1080.0])),
            // GPU Rendering hint ignored:
            (10, Value::Int(4)),
            // Stale FX-Editor IDs absent from plugin.params:
            (27, Value::Int(0)),
            (240, Value::Int(1)),
            (252, Value::Vec2([1080.0, 2116.8])),
            (369, Value::Int(0)),
        ];
        assert!(controls.draws(&values, &[]));
        // View = Matte is also supported.
        assert!(controls.draws(&[(3, Value::Int(2))], &[]));
        // Stale IDs and active glow/matte controls are never in `deciding`.
        assert!(!controls.deciding.contains(&27));
        assert!(!controls.deciding.contains(&240));
        assert!(!controls.deciding.contains(&1001));
        assert!(!controls.deciding.contains(&1002));
        assert!(!controls.deciding.contains(&1019));
        // Color Correct sliders are in `deciding`.
        for id in 1007..=1016 {
            assert!(controls.deciding.contains(&id));
        }
    }

    #[test]
    fn falls_back_for_unsupported_modes_color_correct_and_keyframes() {
        let def = glow_darks_plugin();
        let controls = Controls::of(&def).expect("controls");

        // PixelChooser != Off
        assert!(!controls.draws(&[(102, Value::Int(2))], &[]));
        // View Mask / Matte == true
        assert!(!controls.draws(&[(104, Value::Bool(true))], &[]));
        // Premultiplied == false
        assert!(!controls.draws(&[(101, Value::Bool(false))], &[]));
        // Compare Mode != Off
        assert!(!controls.draws(&[(9001, Value::Int(2))], &[]));
        // Non-default Mocha Project Data blob
        assert!(!controls.draws(&[(17, Value::Bytes(vec![1, 2, 3, 4].into()))], &[]));

        // Every Color Correct slider triggers fallback when non-zero
        for id in 1007..=1016 {
            assert!(controls.draws(&[(id, Value::Float(0.0))], &[]));
            assert!(!controls.draws(&[(id, Value::Float(5.0))], &[]));
        }

        // Unsupported View option in an extended plugin version falls back
        let mut with_extra_view = def.clone();
        if let Some(p) = with_extra_view.params.iter_mut().find(|p| p.id == 3) {
            p.kind = ParamKind::Popup {
                options: vec!["Output".into(), "Matte".into(), "Glow Only".into()],
            };
        }
        let view_controls = Controls::of(&with_extra_view).expect("view controls");
        assert!(view_controls.draws(&[(3, Value::Int(1))], &[]));
        assert!(view_controls.draws(&[(3, Value::Int(2))], &[]));
        assert!(!view_controls.draws(&[(3, Value::Int(3))], &[]));

        // Animated Color Correct triggers fallback from frame 0
        let key = ParameterKeys {
            id: 1008,
            keys: vec![ParameterKey {
                time: bae_model::Time::ZERO,
                keyframe: Keyframe::linear(Value::Float(10.0)),
            }],
            spatial: false,
            expression: None,
        };
        assert!(!controls.draws(&[], &[key]));

        // Expression on Compare Mode triggers fallback
        let expr = ParameterKeys {
            id: 9001,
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
