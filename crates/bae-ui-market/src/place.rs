//! Where BAE has what is in a plug-in, and what one click does with it. Both follow from the kind
//! of thing it is: its author cannot say otherwise.

use bae_market::Installed;
use bae_market::catalog::Kind;
use bae_ui::{Invocation, tr};
use serde_json::json;

use crate::panel::name_of;

/// The panel of effects and presets.
const EFFECTS: &str = "effects";

/// Keep the usual actions for mixed packages, including tools with an optional panel.
#[cfg(target_os = "linux")]
pub(crate) fn panels_only(listing: &bae_market::Listing) -> bool {
    if listing.shelves.is_empty() {
        return listing.kind.id() == "ae-extension";
    }
    listing
        .shelves
        .iter()
        .all(|shelf| matches!(shelf.kind(), "panel" | "ae-extension"))
}

/// One thing a plug-in has in it.
pub(crate) struct Place {
    /// What it is called there.
    pub name: String,
    /// `Effect > Stylize`.
    pub at: String,
    /// Opens the panel that lists it, with it, or the page of Preferences where it is.
    pub shows: Option<Invocation>,
    pub button: Button,
}

/// The button beside it.
pub(crate) struct Button {
    /// In English.
    pub text: &'static str,
    /// It is put onto the selected layers: there have to be some.
    pub wants_layers: bool,
    pub does: Invocation,
}

/// `parts`, each in the user's language, as a way through the menus.
fn way(parts: &[&str]) -> String {
    let parts: Vec<&str> = parts.iter().map(|part| tr(part)).collect();
    parts.join(" > ")
}

/// Use the same host-defined destinations before and after installation.
pub(crate) fn destination(listing: &bae_market::Listing) -> String {
    let kind = listing.primary_kind();
    match kind {
        "panel" => of_kind(Kind::AeExtension),
        "tool" => way(&["Preferences", "Previews", "Built-in Replacements"]),
        "viewer-guide" => way(&["Grid and Guide Options"]),
        "skin" => skin_place(
            listing
                .shelves
                .first()
                .and_then(|s| s.category())
                .unwrap_or(&listing.category)
                == "motion",
        ),
        _ => data_place(kind).unwrap_or_else(|| of_kind(listing.kind)),
    }
}

/// Where what is mainly a `kind` will be.
pub(crate) fn of_kind(kind: Kind) -> String {
    match kind {
        Kind::Effect | Kind::AePlugin => way(&["Effect"]),
        Kind::Preset => way(&["Effects & Presets", "Animation Presets"]),
        Kind::Script => tr("Animation > Script Tools").to_owned(),
        Kind::Template => way(&["File", "New", "From Template"]),
        Kind::AeScript => way(&["File", "Scripts"]),
        Kind::AeExtension => way(&["Window", "Extensions"]),
        Kind::Font => way(&["Character", "Font List"]),
        Kind::Skin => skin_place(false),
    }
}

fn skin_place(motion: bool) -> String {
    way(&[
        "Preferences",
        "Appearance",
        if motion { "Response Motion" } else { "Skin" },
    ])
}

/// Locations are host-defined, so a package cannot advertise an arbitrary action.
pub(crate) fn data_place(kind: &str) -> Option<String> {
    let parts: &[&str] = match kind {
        "workspace" => &["Window", "Workspace"],
        "keymap" => &["Keyboard Shortcuts", "Preset"],
        "composition-preset" => &["Composition Settings", "Preset"],
        "output-preset" => &["Render Queue", "Output Module Templates"],
        "brush" => &["Brushes"],
        "lut" => &["Effect Controls", "Apply Color LUT"],
        "essential-graphics" => &["Effects & Presets"],
        "graphic" | "picture" | "video" | "sound-effect" | "music" | "model" => {
            &["Effects & Presets", "Footage"]
        }
        "tutorial" => &["File", "New", "From Template"],
        "language" => &["Preferences", "Appearance", "Language / 语言"],
        "plugin-names" => &["Effect Controls", "Parameter Names"],
        "easing" => &["Keyframe Assistant", "Easing Presets"],
        "expression" => &["Expression Language Menu", "Installed Expressions"],
        "text-style" => &["Character", "Text Styles"],
        "palette" => &["Color Picker", "Palettes"],
        "agent-skill" => &["Agent", "MCP"],
        _ => return None,
    };
    Some(way(parts))
}

/// Everything in `plugin` that somebody can use, in the order of its manifest.
pub(crate) fn places(plugin: &Installed) -> Vec<Place> {
    let manifest = &plugin.manifest;
    let id = plugin.id();
    let name = |kind: &str, id: &str, name: &str| {
        let theirs = plugin.locale.get(&[kind, id, "name"]);
        theirs.unwrap_or(name).to_owned()
    };
    let file = |file: &str| {
        let parts = file.split('/');
        parts.fold(plugin.path.clone(), |path, part| path.join(part))
    };
    let mut all = Vec::new();
    for effect in &manifest.effects {
        // (As the menu has it: it leaves a space before the name where it is.)
        let category = match effect.category.trim() {
            "" => tr("Uncategorized"),
            _ => effect.category.as_str(),
        };
        let name = name("effect", &effect.id, &effect.name);
        let match_name = manifest.effect_full_id(effect);
        all.push(Place {
            at: format!("{} > {category}", tr("Effect")),
            shows: Some(Invocation::search_in(EFFECTS, &name)),
            button: Button {
                text: "Add to Layer",
                wants_layers: true,
                does: Invocation::with_params(
                    "motion.effect.apply",
                    json!({ "match_name": match_name }),
                ),
            },
            name,
        });
    }
    for preset in &manifest.presets {
        let name = name("preset", &preset.id, &preset.name);
        let folder = way(&["Effects & Presets", "Animation Presets"]);
        all.push(Place {
            at: format!("{folder} > {}", name_of(plugin)),
            shows: Some(Invocation::search_in(EFFECTS, &name)),
            button: Button {
                text: "Add to Layer",
                wants_layers: true,
                does: Invocation::with_params(
                    "motion.anim.apply_animation_preset",
                    json!({ "path": file(&preset.file) }),
                ),
            },
            name,
        });
    }
    for plugin in &manifest.ae_plugins {
        // (Which effects are in it, and where in the menu, only the plug-in itself says.)
        let name = name("ae_plugin", &plugin.id, &plugin.name);
        let search = Invocation::search_in(EFFECTS, &plugin.name);
        all.push(Place {
            name,
            at: of_kind(Kind::AePlugin),
            shows: Some(search.clone()),
            button: Button {
                text: "Show",
                wants_layers: false,
                does: search,
            },
        });
    }
    for script in &manifest.ae_scripts {
        let button = match script.panel {
            true => (
                "Open",
                Invocation::with_params(
                    bae_ui::action::ids::OPEN_PANEL,
                    json!({ "id": format!("scriptui.market.{id}/{}", script.id) }),
                ),
            ),
            false => (
                "Run",
                Invocation::with_params(
                    "motion.file.run_script",
                    json!({ "path": file(&script.file) }),
                ),
            ),
        };
        all.push(Place {
            name: name("ae_script", &script.id, &script.name),
            at: match script.panel {
                true => way(&["Window"]),
                false => of_kind(Kind::AeScript),
            },
            shows: script.panel.then(|| button.1.clone()),
            button: Button {
                text: button.0,
                wants_layers: false,
                does: button.1,
            },
        });
    }
    let locale = bae_ui::i18n::lang().locale();
    for folder in manifest.ae_extensions.iter().map(|one| file(&one.folder)) {
        let Ok(bundle) = bae_cep::manifest::read(&folder, locale) else {
            continue;
        };
        for extension in bundle.extensions {
            // (Those without a name in the menu are opened by another one.)
            let Some(name) = extension.menu else {
                continue;
            };
            let action = match extension.kind {
                bae_cep::UiKind::ModalDialog => "cep.open_modal",
                _ => bae_ui::action::ids::OPEN_PANEL,
            };
            let key = extension.id.bytes().map(|b| format!("{b:02x}"));
            let mut params = json!({ "id": format!("cep.{}", key.collect::<String>()) });
            if let Some(size) = extension.size {
                params["float"] = json!(size);
            }
            let opens = Invocation::with_params(action, params);
            all.push(Place {
                name,
                at: of_kind(Kind::AeExtension),
                shows: Some(opens.clone()),
                button: Button {
                    text: "Open",
                    wants_layers: false,
                    does: opens,
                },
            });
        }
    }
    for font in &manifest.fonts {
        let panel = json!({ "id": "character" });
        let panel = Invocation::with_params(bae_ui::action::ids::OPEN_PANEL, panel);
        all.push(Place {
            name: name("font", &font.id, &font.name),
            at: of_kind(Kind::Font),
            shows: Some(panel.clone()),
            button: Button {
                text: "Open Character Panel",
                wants_layers: false,
                does: panel,
            },
        });
    }
    let motion = !manifest.skins.is_empty()
        && manifest.market.as_ref().is_some_and(|m| {
            m.category == "motion"
                && m.kind
                    .as_deref()
                    .or_else(|| manifest.kinds().first().copied())
                    == Some("skin")
        });
    let action = if motion {
        bae_ui::skin::USE_MOTION
    } else {
        bae_ui::skin::USE
    };
    for skin in &manifest.skins {
        let worn = format!("{}{id}/{}", bae_ui::skin::PLUGGED_PREFIX, skin.id);
        all.push(Place {
            name: name("skin", &skin.id, &skin.name),
            at: skin_place(motion),
            shows: Some(Invocation::with_params(
                bae_ui::settings::ACTION,
                json!({ "page": "appearance" }),
            )),
            button: Button {
                text: "Wear It",
                wants_layers: false,
                does: Invocation::with_params(action, json!({ "skin": worn })),
            },
        });
    }
    for item in &manifest.data {
        let title = name("data", &item.id, &item.name);
        let Some(at) = data_place(&item.kind) else {
            continue;
        };
        let action = match item.kind.as_str() {
            "workspace" => Invocation::with_params(
                bae_ui::action::ids::SWITCH_WORKSPACE,
                json!({"id":format!("{}{}.{}",bae_ui::data::PREFIX,id,item.id)}),
            ),
            "keymap" => Invocation::new(bae_ui::action::ids::KEYBOARD_SHORTCUTS),
            "language" => {
                Invocation::with_params(bae_ui::settings::ACTION, json!({"page":"appearance"}))
            }
            "tutorial" => Invocation::with_params(
                bae_ui::action::ids::NEW_PROJECT,
                json!({"template":file(&item.file)}),
            ),
            "essential-graphics" | "graphic" | "picture" | "video" | "sound-effect" | "music"
            | "model" => Invocation::search_in(EFFECTS, &title),
            _ => continue,
        };
        all.push(Place {
            name: title,
            at,
            shows: Some(action.clone()),
            button: Button {
                text: if item.kind == "tutorial" {
                    "New Project from It"
                } else {
                    "Open"
                },
                wants_layers: false,
                does: action,
            },
        });
    }
    let commands = manifest.commands.iter().filter(|c| c.menu.is_some());
    let commands = commands.map(|c| ("command", format!("plugin.{id}.{}", c.id), &c.id, &c.name));
    let automations = manifest.automations.iter();
    let automations = automations.map(|a| {
        (
            "automation",
            format!("script.{id}.{}", a.id),
            &a.id,
            &a.name,
        )
    });
    for (kind, command, id, title) in commands.chain(automations) {
        all.push(Place {
            name: name(kind, id, title),
            at: of_kind(Kind::Script),
            shows: None,
            button: Button {
                text: "Run",
                wants_layers: false,
                does: Invocation::new(command),
            },
        });
    }
    for template in &manifest.templates {
        all.push(Place {
            name: name("template", &template.id, &template.name),
            at: of_kind(Kind::Template),
            shows: None,
            button: Button {
                text: "New Project from It",
                wants_layers: false,
                does: Invocation::with_params(
                    bae_ui::action::ids::NEW_PROJECT,
                    json!({ "template": file(&template.file) }),
                ),
            },
        });
    }
    all
}

/// All of `places` in one line: where they are, and what opens them there.
pub(crate) fn together(
    plugin: &Installed,
    places: &[Place],
) -> Option<(String, Option<Invocation>)> {
    let kind = plugin
        .manifest
        .market
        .as_ref()
        .and_then(|m| m.kind.as_deref())
        .or_else(|| plugin.manifest.kinds().first().copied());
    if let Some(at) = kind.and_then(data_place) {
        let opens = places
            .iter()
            .find(|p| p.at == at)
            .and_then(|p| p.shows.clone());
        return Some((at, opens));
    }
    let first = places.first()?;
    let shows = match places {
        [one] => one.shows.clone(),
        // (Presets are in a folder of the plug-in's name: that finds all of them.)
        _ if places.iter().all(|p| p.at == first.at) && !plugin.manifest.presets.is_empty() => {
            Some(Invocation::search_in(EFFECTS, name_of(plugin)))
        }
        _ => first.shows.clone(),
    };
    Some((first.at.clone(), shows))
}

/// What is said once `plugin` was installed.
pub(crate) fn said(plugin: &Installed) -> String {
    if !plugin.enabled && !plugin.manifest.ae_plugins.is_empty() {
        return tr("Enable it in Installed to use it.").to_owned();
    }

    let at = together(plugin, &places(plugin)).map(|(at, _)| at);
    let text = match at {
        Some(_) => tr("“{name}” is installed: {place}."),
        None => tr("“{name}” is installed."),
    };
    text.replace("{name}", name_of(plugin))
        .replace("{place}", &at.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use bae_market::{Origin, Store};
    use bae_platform::AppDirs;
    use std::path::Path;

    use super::*;

    /// Our own ones, one of each kind.
    #[test]
    fn everything_has_a_place_and_a_button_by_its_kind() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::new(&AppDirs::under_root(root.path()));
        let of = |name: &str| {
            let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/market");
            let staged = store.stage(&plugins.join(name)).unwrap();
            let approval = staged.ask().map(|ask| ask.approval);
            let id = staged.id().to_owned();
            (store.install(staged, Origin::File, approval.as_deref())).unwrap();
            let plugin = store.get(&id).unwrap();
            let places = places(&plugin);
            let (at, shows) = together(&plugin, &places).unwrap();
            let finds = shows.map(|s| s.params["search"].as_str().unwrap().to_owned());
            (places, at, finds)
        };
        let (places, at, finds) = of("halftone");
        assert_eq!((places.len(), at.as_str()), (1, "Effect > Stylize"));
        assert_eq!(finds.as_deref(), Some("Halftone"));
        assert!(places[0].button.wants_layers);
        let params = &places[0].button.does.params;
        assert_eq!(params["match_name"], "org.bae.halftone/halftone");

        let (places, at, finds) = of("entrances");
        assert!(places.len() > 5);
        assert_eq!(
            at,
            "Effects & Presets > Animation Presets > Entrances and Exits"
        );
        assert_eq!(finds.as_deref(), Some("Entrances and Exits"));
        let file = places[0].button.does.params["path"].as_str().unwrap();
        assert!(Path::new(file).is_file(), "{file}");

        let (places, at, finds) = of("stagger");
        assert_eq!((at.as_str(), finds), ("Animation > Script Tools", None));
        let command = &places[0].button.does.id;
        assert!(command.contains(".org.bae.stagger."), "{command}");

        let (places, at, _) = of("lower-thirds");
        assert_eq!(at, "File > New > From Template");
        let file = places[0].button.does.params["template"].as_str().unwrap();
        assert!(Path::new(file).is_file(), "{file}");
    }

    fn check_skin(market: &str, blue: &str, location: &str, action: &str) {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("night");
        std::fs::create_dir(&folder).unwrap();
        let manifest = format!(
            "schema_version = 1\n[plugin]\nid = \"com.example.night\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">={}\"\nname = \"Night\"\n{market}[[skin]]\nid = \"blue\"\nname = \"Blue Night\"\nfile = \"blue.toml\"\n",
            bae_platform::VERSION
        );
        std::fs::write(folder.join("bae-plugin.toml"), manifest).unwrap();
        std::fs::write(folder.join("blue.toml"), blue).unwrap();
        let store = Store::new(&AppDirs::under_root(root.path()));
        let staged = store.stage(&folder).unwrap();
        assert!(staged.ask().is_none(), "there is no code in it");
        store.install(staged, Origin::File, None).unwrap();
        let places = places(&store.get("com.example.night").unwrap());
        let [place] = &places[..] else {
            panic!("{}", places.len());
        };
        assert_eq!(place.name, "Blue Night");
        assert_eq!(place.at, location);
        assert_eq!(place.shows.as_ref().unwrap().params["page"], "appearance");
        assert_eq!(place.button.does.id, action);
        let skin = place.button.does.params["skin"].as_str().unwrap();
        assert_eq!(skin, "market:com.example.night/blue");
    }

    #[test]
    fn a_skin_is_worn_with_one_click() {
        check_skin(
            "",
            "[colors]\npanel = '#141d2e'\n",
            "Preferences > Appearance > Skin",
            bae_ui::skin::USE,
        );
    }

    #[test]
    fn motion_packs_leave_the_color_skin_alone() {
        check_skin(
            "[market]\ncategory = 'motion'\n",
            "skin_version = 2\n[motion]\nmovement = 0.18\n",
            "Preferences > Appearance > Response Motion",
            bae_ui::skin::USE_MOTION,
        );
    }

    #[test]
    fn a_script_for_after_effects_runs_and_its_panel_opens() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("tools");
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = format!(
            "schema_version = 1\n[plugin]\nid = \"com.example.tools\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">={}\"\nname = \"Tools\"\n[[ae_script]]\nid = \"number\"\nname = \"Number Layers\"\nfile = \"number.jsx\"\n[[ae_script]]\nid = \"panel\"\nname = \"Tools\"\nfile = \"panel.jsx\"\npanel = true\n",
            bae_platform::VERSION
        );
        std::fs::write(folder.join("bae-plugin.toml"), manifest).unwrap();
        for name in ["number.jsx", "panel.jsx"] {
            std::fs::write(folder.join(name), "alert(1);").unwrap();
        }
        let store = Store::new(&AppDirs::under_root(root.path()));
        let staged = store.stage(&folder).unwrap();
        let approval = staged.ask().unwrap().approval;
        assert!(store.install(staged, Origin::File, None).is_err());
        let staged = store.stage(&folder).unwrap();
        (store.install(staged, Origin::File, Some(&approval))).unwrap();
        let places = places(&store.get("com.example.tools").unwrap());
        let shown = places.iter().map(|p| (p.at.as_str(), p.button.text));
        let shown: Vec<_> = shown.collect();
        assert_eq!(shown, [("File > Scripts", "Run"), ("Window", "Open")]);
        let file = places[0].button.does.params["path"].as_str().unwrap();
        assert!(Path::new(file).is_file(), "{file}");
        let panel = &places[1].button.does;
        assert_eq!(panel.id, bae_ui::action::ids::OPEN_PANEL);
        assert_eq!(
            panel.params["id"],
            "scriptui.market.com.example.tools/panel"
        );
    }

    #[test]
    fn an_extension_opens_its_panel() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("tools");
        std::fs::create_dir_all(folder.join("panel/CSXS")).unwrap();
        let manifest = format!(
            "schema_version = 1\n[plugin]\nid = \"com.example.panel\"\nversion = \"1.0.0\"\napi = \"1.1\"\nhost = \">={}\"\nname = \"Panel\"\n[[ae_extension]]\nid = \"panel\"\nname = \"Panel\"\nfolder = \"panel\"\n",
            bae_platform::VERSION
        );
        std::fs::write(folder.join("bae-plugin.toml"), manifest).unwrap();
        let xml = r#"<ExtensionManifest ExtensionBundleId="a" ExtensionBundleVersion="1.0">
  <ExtensionList><Extension Id="a.b"/></ExtensionList>
  <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[20.0,99.9]"/></HostList></ExecutionEnvironment>
  <DispatchInfoList><Extension Id="a.b"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>My Tools</Menu><Geometry><Size><Height>300</Height><Width>200</Width></Size></Geometry></UI>
  </DispatchInfo></Extension></DispatchInfoList>
</ExtensionManifest>"#;
        std::fs::write(folder.join("panel/CSXS/manifest.xml"), xml).unwrap();
        std::fs::write(folder.join("panel/index.html"), "<p>1</p>").unwrap();
        let store = Store::new(&AppDirs::under_root(root.path()));
        let staged = store.stage(&folder).unwrap();
        let approval = staged.ask().unwrap().approval;
        store
            .install(staged, Origin::File, Some(&approval))
            .unwrap();
        let places = places(&store.get("com.example.panel").unwrap());
        let [place] = &places[..] else {
            panic!("{}", places.len());
        };
        assert_eq!(
            (place.name.as_str(), place.at.as_str()),
            ("My Tools", "Window > Extensions")
        );
        let opens = &place.button.does;
        assert_eq!(opens.id, bae_ui::action::ids::OPEN_PANEL);
        assert_eq!(opens.params["id"], "cep.612e62");
        assert_eq!(opens.params["float"], json!([200, 300]));
    }
}
