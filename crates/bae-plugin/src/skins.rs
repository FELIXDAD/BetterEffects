//! Skins in a plug-in (`[[skin]]`): files as Preferences imports them (docs/ui/skins.md). The
//! interface reads them; here is said what is wrong with one before anybody installs it.

use crate::diag::Diagnostic;
use crate::manifest::PluginManifest;
use crate::package::PackageSource;

/// The colors a skin may set, as `bae_ui::skin::Palette` has them (a test of the market compares).
pub const COLORS: &[&str] = &[
    "window",
    "panel",
    "surface",
    "field",
    "field_hover",
    "row",
    "hover",
    "pressed",
    "control",
    "selected",
    "name_field",
    "name_text",
    "border",
    "separator",
    "title_bar",
    "title_text",
    "text_bright",
    "text_strong",
    "text",
    "text_dim",
    "text_disabled",
    "accent",
    "accent_hover",
    "accent_dim",
    "accent_fill",
    "accent_fill_hover",
    "on_accent",
    "playhead",
    "keyframe",
    "work_area",
    "success",
    "warning",
    "error",
];

/// The colors of `[labels]`, as `bae_ui::skin::LABEL_KEYS` has them.
pub const LABELS: &[&str] = &[
    "red",
    "yellow",
    "aqua",
    "pink",
    "lavender",
    "peach",
    "sea_foam",
    "blue",
    "green",
    "purple",
    "orange",
    "brown",
    "fuchsia",
    "cyan",
    "sandstone",
    "dark_green",
];

/// Text and what is behind it, where a skin that gives both has to be readable.
const READ: &[(&str, &[&str])] = &[
    (
        "text",
        &["panel", "surface", "field", "row", "hover", "selected"],
    ),
    (
        "text_dim",
        &["panel", "surface", "field", "row", "hover", "selected"],
    ),
    ("name_text", &["name_field"]),
    ("on_accent", &["accent_fill", "accent_fill_hover"]),
    ("title_text", &["title_bar"]),
];

/// What WCAG asks of small text.
const READABLE: f64 = 4.5;

/// What is wrong with the skins of `manifest`. (That their files are there is looked at before.)
pub(crate) fn check(manifest: &PluginManifest, source: &dyn PackageSource) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    for skin in &manifest.skins {
        let Ok(text) = source.read_text(&skin.file) else {
            continue;
        };
        let mut wrong = |what: String| found.push(Diagnostic::error(&skin.file, what));
        let table: toml::Table = match toml::from_str(&text) {
            Ok(table) => table,
            Err(e) => {
                wrong(e.message().to_owned());
                continue;
            }
        };
        // The UI's versioned reader resolves inherited colors and checks assets on load.
        if let Some(version) = table.get("skin_version") {
            match version.as_integer() {
                Some(1) => {}
                Some(2) => continue,
                _ => {
                    wrong("unsupported skin_version".into());
                    continue;
                }
            }
        }
        let colors = |name: &str| table.get(name).and_then(toml::Value::as_table);
        if colors("colors").is_none_or(toml::Table::is_empty) {
            wrong("a skin needs [colors] (docs/ui/skins.md)".to_owned());
        }
        for (part, known) in [("colors", COLORS), ("labels", LABELS)] {
            for (name, color) in colors(part).into_iter().flatten() {
                if !known.contains(&name.as_str()) {
                    let known = known.join(", ");
                    wrong(format!("[{part}]: there is no `{name}`, only {known}"));
                } else if color.as_str().and_then(rgb).is_none() {
                    wrong(format!(
                        "[{part}]: `{name}` must be a color, as \"#1d2738\""
                    ));
                }
            }
        }
    }
    found
}

/// The text of the skin file `text` that is hard to read, with what is behind it and the contrast.
pub(crate) fn hard_to_read(text: &str) -> Vec<(&'static str, &'static str, f64)> {
    let table: toml::Table = toml::from_str(text).unwrap_or_default();
    let color = |name: &str| rgb(table.get("colors")?.get(name)?.as_str()?);
    let mut hard = Vec::new();
    for (text, grounds) in READ {
        for ground in *grounds {
            if let (Some(a), Some(b)) = (color(text), color(ground)) {
                let contrast = contrast(a, b);
                if contrast < READABLE {
                    hard.push((*text, *ground, contrast));
                }
            }
        }
    }
    hard
}

fn rgb(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let part = |at: usize| u8::from_str_radix(digits.get(at..at + 2)?, 16).ok();
    let hex = digits.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then_some([part(0)?, part(2)?, part(4)?])
}

/// WCAG 2: 1 to 21.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let luminance = |color: [u8; 3]| {
        let [r, g, b] = color.map(|c| {
            let c = f64::from(c) / 255.0;
            match c <= 0.040_45 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{MemorySource, Package};

    const NIGHT: &str = "[colors]\npanel = \"#141d2e\"\ntext = \"#b7c5dd\"\n";

    fn problems(skin: &str) -> String {
        let manifest = format!(
            "schema_version = 1\n[plugin]\nid = \"com.example.night\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">={}\"\nname = \"Night\"\n[[skin]]\nid = \"night\"\nname = \"Night\"\nfile = \"night.toml\"\n",
            bae_platform::VERSION
        );
        let files = MemorySource::new("night")
            .with_file("bae-plugin.toml", manifest)
            .with_file("night.toml", skin);
        match Package::load(&files) {
            Ok(package) => {
                let shelves = package.manifest.shelves();
                assert!(matches!(shelves[..], [("skin", _)]), "{shelves:?}");
                String::new()
            }
            Err(diags) => format!("{diags:?}"),
        }
    }

    #[test]
    fn a_versioned_skin_can_inherit_the_entire_palette() {
        assert_eq!(problems("skin_version=2\n[shape]\nradius=12"), "");
        assert!(problems("skin_version=2\n[shape]\nradius=500").contains("shape.radius"));
        assert!(problems("skin_version=1").contains("a skin needs [colors]"));
        assert!(problems("skin_version=7").contains("unsupported skin_version"));
    }

    #[test]
    fn a_skin_is_a_file_of_known_colors() {
        assert_eq!(problems(NIGHT), "");
        let night = |more: &str| problems(&format!("{NIGHT}{more}"));
        assert!(night("glow = \"#ffffff\"\n").contains("there is no `glow`"));
        assert!(night("text_dim = \"grey\"\n").contains("`text_dim` must be a color"));
        assert!(night("text_dim = \"#ééé\"\n").contains("`text_dim` must be a color"));
        assert!(night("[labels]\nteal = \"#ffffff\"\n").contains("[labels]: there is no `teal`"));
        assert_eq!(night("[labels]\nred = \"#cc3344\"\n"), "");
        assert!(problems("name = \"Night\"\n").contains("a skin needs [colors]"));
        assert!(problems("[colors").contains("night.toml"));
    }

    #[test]
    fn secondary_text_on_a_selected_row_must_be_readable() {
        let night = include_str!("../../../plugins/market/night-harbor/skins/night-harbor.toml");
        assert!(hard_to_read(night).is_empty());
        let dim = "[colors]\ntext_dim = \"#8b9bb8\"\nselected = \"#2d4468\"\n";
        assert!(matches!(
            hard_to_read(dim)[..],
            [("text_dim", "selected", _)]
        ));
    }

    #[test]
    fn text_nobody_can_read_is_found() {
        assert_eq!(hard_to_read(NIGHT), []);
        let grey = "[colors]\npanel = \"#777777\"\nfield = \"#000000\"\ntext = \"#888888\"\n";
        let found = hard_to_read(grey);
        let [("text", "panel", contrast)] = found[..] else {
            panic!("{found:?}");
        };
        assert!((1.2..1.3).contains(&contrast), "{contrast}");
    }
}
