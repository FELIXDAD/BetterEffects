//! Skins in a plug-in (`[[skin]]`): files as Preferences imports them (docs/ui/skins.md). The
//! interface reads them; here is said what is wrong with one before anybody installs it.

use crate::diag::Diagnostic;
use crate::manifest::PluginManifest;
use crate::package::PackageSource;

/// Keep just the two picker flags from the mandatory package validation.
pub(crate) fn check(
    manifest: &PluginManifest,
    source: &dyn PackageSource,
    diags: &mut Vec<Diagnostic>,
) -> Vec<[bool; 2]> {
    let mut pickers = Vec::with_capacity(manifest.skins.len());
    for skin in &manifest.skins {
        let mut flags = [false; 2];
        if let Ok(text) = source.read_text(&skin.file) {
            match bae_prefs::skin::resolve_package(&text) {
                Ok(data) => flags = [!data.motion_only, data.extension.has_motion()],
                Err(problem) => diags.push(Diagnostic::error(&skin.file, problem)),
            }
        }
        pickers.push(flags);
    }
    pickers
}

#[cfg(test)]
mod tests {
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
        assert!(night("glow = \"#ffffff\"\n").contains("unknown colors.glow"));
        assert!(night("text_dim = \"grey\"\n").contains("invalid colors.text_dim"));
        assert!(night("text_dim = \"#ééé\"\n").contains("invalid colors.text_dim"));
        assert!(night("[labels]\nteal = \"#ffffff\"\n").contains("unknown labels.teal"));
        assert_eq!(night("[labels]\nred = \"#cc3344\"\n"), "");
        assert!(problems("name = \"Night\"\n").contains("a skin needs [colors]"));
        assert!(problems("[colors").contains("night.toml"));
    }

    #[test]
    fn published_skins_are_checked_against_inherited_colors() {
        let issues = |skin| bae_prefs::skin::resolve_package(skin).unwrap().issues;
        let night = include_str!("../../../plugins/market/night-harbor/skins/night-harbor.toml");
        assert!(issues(night).is_empty(), "{:?}", issues(night));
        let dim = "[colors]\ntext_dim = \"#8b9bb8\"\nselected = \"#2d4468\"\n";
        assert!(
            issues(dim)
                .iter()
                .any(|e| e.starts_with("text_dim on selected"))
        );
        assert!(
            issues("[colors]\npanel = \"#ffffff\"")
                .iter()
                .any(|e| e.starts_with("text on panel"))
        );
    }
}
