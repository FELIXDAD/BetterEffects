//! Where BAE has what is in a plug-in, and what one click does with it. Both follow from the kind
//! of thing it is: its author cannot say otherwise.

use bae_market::Installed;
use bae_market::catalog::Kind;
use bae_ui::{Invocation, tr};
use serde_json::json;

use crate::panel::name_of;

/// The panel of effects and presets.
const EFFECTS: &str = "effects";

/// One thing a plug-in has in it.
pub(crate) struct Place {
    /// What it is called there.
    pub name: String,
    /// `Effect > Stylize`.
    pub at: String,
    /// Opens Effects & Presets with it, if it is listed there.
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

/// Where what is mainly a `kind` will be.
pub(crate) fn of_kind(kind: Kind) -> String {
    match kind {
        Kind::Effect => way(&["Effect"]),
        Kind::Preset => way(&["Effects & Presets", "Animation Presets"]),
        Kind::Script => way(&["Animation", "Script Tools"]),
        Kind::Template => way(&["File", "New", "From Template"]),
        Kind::AeExtension => way(&["Window", "Extensions"]),
    }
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
