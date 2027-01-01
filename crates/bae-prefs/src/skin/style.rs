//! The small, fully resolved part of a skin that drawing code needs.
//! No names, paths, allocations or lookups survive into a frame.

use super::{Section, color};
use toml::Value;

macro_rules! options {
    ($($name:ident { $($variant:ident = $text:literal),+ })+) => {$(
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            fn parse(value: &Value) -> Option<Self> {
                match value.as_str()? {
                    $($text => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    )+};
}

options! {
    Density { Standard = "standard", Compact = "compact", Roomy = "roomy" }
    Header { Classic = "classic", Tinted = "tinted" }
    Tabs { Classic = "classic", Accent = "accent", Pill = "pill" }
    Button { Classic = "classic", Flat = "flat", Outline = "outline" }
    Slider { Classic = "classic", Filled = "filled" }
    Dropdown { Classic = "classic", Flat = "flat" }
    Switch { Classic = "classic", Square = "square" }
    Bar { Bevel = "bevel", Flat = "flat", Outline = "outline" }
    Key { Classic = "classic", Split = "split", Diamond = "diamond", Dot = "dot" }
    Playhead { Flag = "flag", Triangle = "triangle" }
    Ruler { Classic = "classic", Compact = "compact" }
}

fn number(min: f64, max: f64) -> impl Fn(&Value) -> Option<f32> {
    move |v| {
        let n = v.as_float().or_else(|| v.as_integer().map(|n| n as f64))?;
        (min..=max).contains(&n).then_some(n as f32)
    }
}

fn pixels(max: u8) -> impl Fn(&Value) -> Option<u8> {
    move |v| u8::try_from(v.as_integer()?).ok().filter(|n| *n <= max)
}

fn bounded(min: f64, max: f64) -> impl Fn(&Value) -> Option<f32> {
    move |v| {
        let n = v.as_float().or_else(|| v.as_integer().map(|n| n as f64))?;
        n.is_finite().then(|| n.clamp(min, max) as f32)
    }
}

fn ink(v: &Value) -> Option<Option<[u8; 3]>> {
    color(v.as_str()?).map(Some)
}

// Keep the type, default and accepted range together. A missing override
// leaves the widget's own metric alone (e.g. form vs. dialog buttons).
macro_rules! section {
    ($name:ident { $($field:ident: $ty:ty = $default:expr => $read:expr),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name { $(pub $field: $ty),+ }
        impl $name {
            const CLASSIC: Self = Self { $($field: $default),+ };
            pub(super) fn read(s: &mut Section) -> Result<Self, String> {
                Ok(Self { $($field: s.get(stringify!($field), $read)?.unwrap_or($default)),+ })
            }
        }
    };
}

section!(Shape {
    radius: Option<u8> = None => |v| pixels(16)(v).map(Some),
    border: f32 = 1.0 => number(1., 2.),
    divider: f32 = 4.0 => number(2., 8.),
    shadow: Option<u8> = None => |v| pixels(32)(v).map(Some),
    density: Density = Density::Standard => Density::parse,
});
section!(Font {
    size: f32 = 11.5 => number(11., 16.),
    small: f32 = 10.5 => number(10., 16.),
});
section!(Parts {
    header: Header = Header::Classic => Header::parse,
    tabs: Tabs = Tabs::Classic => Tabs::parse,
    button: Button = Button::Classic => Button::parse,
    slider: Slider = Slider::Classic => Slider::parse,
    dropdown: Dropdown = Dropdown::Classic => Dropdown::parse,
    switch: Switch = Switch::Classic => Switch::parse,
    header_fill: Option<[u8; 3]> = None => ink,
    tab_ink: Option<[u8; 3]> = None => ink,
    tab_height: f32 = 28.0 => number(24., 36.),
    tab_gap: f32 = 24.0 => number(10., 28.),
    tab_line: f32 = 1.0 => number(1., 3.),
    control_height: Option<f32> = None => |v| number(18., 32.)(v).map(Some),
    knob: f32 = 13.0 => number(8., 16.),
});
section!(Timeline {
    row_height: f32 = 17.0 => number(17., 32.),
    bar: Bar = Bar::Bevel => Bar::parse,
    bar_radius: f32 = 0.0 => number(0., 6.),
    bar_mix: f32 = 0.62 => number(0.5, 1.),
    key: Key = Key::Classic => Key::parse,
    key_size: f32 = 13.0 => number(7., 15.),
    playhead: Playhead = Playhead::Flag => Playhead::parse,
    line: f32 = 1.0 => number(1., 3.),
    ruler: Ruler = Ruler::Classic => Ruler::parse,
    label_spacing: f32 = 49.5 => number(40., 100.),
});
section!(Motion {
    enabled: bool = true => Value::as_bool,
    speed: f32 = 1.0 => number(0.5, 2.),
    movement: f32 = 0.18 => bounded(0.08, 0.35),
    appear: f32 = 0.12 => bounded(0.08, 0.35),
    disappear: f32 = 0.08 => bounded(0.08, 0.35),
    bounce: f32 = 0.0 => bounded(0., 0.25),
    tint: f32 = 0.35 => bounded(0., 1.),
    lean: f32 = 4.0 => bounded(0., 10.),
    pose_fade: f32 = 0.08 => bounded(0., 0.2),
});
section!(Background {
    opacity: f32 = 1.0 => number(0.8, 1.),
    blur: u8 = 0 => pixels(32),
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinStyle {
    /// False on the stock drawing path, including its three brightness levels.
    pub custom: bool,
    pub shape: Shape,
    pub font: Font,
    pub parts: Parts,
    pub timeline: Timeline,
    pub motion: Motion,
    pub background: Background,
}

impl SkinStyle {
    pub const CLASSIC: Self = Self {
        custom: false,
        shape: Shape::CLASSIC,
        font: Font::CLASSIC,
        parts: Parts::CLASSIC,
        timeline: Timeline::CLASSIC,
        motion: Motion::CLASSIC,
        background: Background::CLASSIC,
    };
}

impl Default for SkinStyle {
    fn default() -> Self {
        Self::CLASSIC
    }
}
