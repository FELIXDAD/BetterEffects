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

/// Only the package-relative asset names and the completed palette's diagnostics survive loading.
#[derive(Clone, Debug)]
pub struct Checked {
    /// Issues prevent installation and listing, but the author can inspect the package.
    pub issues: Vec<String>,
    /// Resolved relative to the skin file, never to the current directory.
    pub assets: Vec<String>,
}

fn read(text: &str, file: &str) -> Result<Checked, String> {
    let table = bae_prefs::skin::parse_table(text)?;
    if table
        .get("skin_version")
        .and_then(toml::Value::as_integer)
        .unwrap_or(1)
        == 1
    {
        // The local legacy importer tolerates unknown names; published v1 files never did.
        let colors = |key: &str| table.get(key).and_then(toml::Value::as_table);
        if colors("colors").is_none_or(toml::Table::is_empty) {
            return Err("a skin needs [colors] (docs/ui/skins.md)".into());
        }
        for (part, known) in [("colors", COLORS), ("labels", LABELS)] {
            for (name, value) in colors(part).into_iter().flatten() {
                if !known.contains(&name.as_str()) {
                    return Err(format!("[{part}]: there is no `{name}`"));
                }
                let hex = value.as_str().and_then(|s| s.strip_prefix('#'));
                if !hex.is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())) {
                    return Err(format!(
                        "[{part}]: `{name}` must be a color, as \"#1d2738\""
                    ));
                }
            }
        }
    }
    let skin = bae_prefs::skin::resolve_table(table)?;
    let dir = file.rsplit_once('/').map(|(dir, _)| dir);
    let mut assets = Vec::new();
    for relative in skin.assets {
        let path = match dir {
            Some(dir) => format!("{dir}/{relative}"),
            None => relative,
        };
        crate::id::check_package_path(&path)?;
        assets.push(path);
    }
    Ok(Checked {
        issues: skin.issues,
        assets,
    })
}

pub(crate) fn check(
    manifest: &PluginManifest,
    source: &dyn PackageSource,
) -> Result<Vec<Checked>, Diagnostic> {
    let mut skins = Vec::new();
    for skin in &manifest.skins {
        let err = |message| Diagnostic::error(&skin.file, message);
        if let Some(root) = source.root() {
            let size =
                std::fs::symlink_metadata(root.join(&skin.file)).map_err(|e| err(e.to_string()))?;
            if !size.is_file() || size.len() > 256 * 1024 {
                return Err(err(
                    "a skin must be a regular TOML file of at most 256 KiB".into()
                ));
            }
        }
        let text = source
            .read_text(&skin.file)
            .map_err(|e| err(e.to_string()))?;
        skins.push(read(&text, &skin.file).map_err(err)?);
    }
    Ok(skins)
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
    fn resolved_skins_check_inherited_colors_and_relative_assets() {
        let night = include_str!("../../../plugins/market/night-harbor/skins/night-harbor.toml");
        assert!(read(night, "night.toml").unwrap().issues.is_empty());
        let dim = "[colors]\ntext_dim = \"#8b9bb8\"\nselected = \"#2d4468\"\n";
        let issues = read(dim, "night.toml").unwrap().issues;
        assert!(
            issues
                .iter()
                .any(|issue| issue.contains("text_dim on selected"))
        );
        let v2 = "skin_version = 2\n[shape]\nradius=12\n[icons]\nSelection='icons/Selection.svg'\n";
        let checked = read(v2, "blue/sky.toml").unwrap();
        assert_eq!(checked.assets, ["blue/icons/Selection.svg"]);
        for invalid in ["radius=17", "typo=1", "radius=nan", "radius=inf"] {
            assert!(read(&v2.replace("radius=12", invalid), "sky.toml").is_err());
        }
        assert!(read(&v2.replace("icons/", "../"), "sky.toml").is_err());
        assert!(read(&v2.replace("Selection", "Unknown"), "sky.toml").is_err());
        let hidden = read("skin_version = 2\n[colors]\ntext='#141414'\n", "x.toml").unwrap();
        assert!(!hidden.issues.is_empty());
    }
}
