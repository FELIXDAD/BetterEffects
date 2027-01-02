//! Plug-in manifests and the data they describe. The host keeps its previous public paths.

pub mod ae_plugin;
pub mod diag;
pub mod id;
pub mod manifest;

pub use bae_plugin_expr as expr;
pub use manifest::PluginManifest;

/// The categories of the Effect menu that effects of plug-ins can be in. (Those of single makers and
/// that of what is out of date are not among them.)
pub const EFFECT_CATEGORIES: &[&str] = &[
    "3D Channel",
    "Audio",
    "Blur & Sharpen",
    "Channel",
    "Color Correction",
    "Distort",
    "Expression Controls",
    "Generate",
    "Immersive Video",
    "Keying",
    "Matte",
    "Noise & Grain",
    "Perspective",
    "Simulation",
    "Stylize",
    "Text",
    "Time",
    "Transition",
    "Utility",
];

/// Whether `tag` is one as the files are named by: `ja`, `zh-CN`, `zh-Hant`, `es-419`.
pub fn is_tag(tag: &str) -> bool {
    let all = |part: &str, is: fn(&u8) -> bool| part.as_bytes().iter().all(is);
    let mut parts = tag.split('-').peekable();
    let language = parts.next().unwrap_or_default();
    if !(2..=3).contains(&language.len()) || !all(language, u8::is_ascii_lowercase) {
        return false;
    }
    let script = |part: &&str| {
        part.len() == 4
            && part.starts_with(|c: char| c.is_ascii_uppercase())
            && all(&part[1..], u8::is_ascii_lowercase)
    };
    parts.next_if(script);
    let region = |part: &&str| {
        part.len() == 2 && all(part, u8::is_ascii_uppercase)
            || part.len() == 3 && all(part, u8::is_ascii_digit)
    };
    parts.next_if(region);
    parts.next().is_none()
}
