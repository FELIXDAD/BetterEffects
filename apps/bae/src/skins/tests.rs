use super::from_plug_ins;
use bae_plugin::{DirSource, PluginModule, PluginRuntime, Scope};
use bae_prefs::{Preferences, keys};
use bae_ui::{settings, skin, theme};
use std::fs;

const PACK: &str = "org.example.skinstartup";
const ACTIVE: &str = "market:org.example.skinstartup/active";
const MOTION: &str = "market:org.example.skinstartup/motion";

fn install() -> (tempfile::TempDir, PluginRuntime) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let mut builder = bae_app::AppBuilder::new();
    builder.add_module(PluginModule);
    let app = builder.build();
    let runtime = app.resource::<PluginRuntime>().unwrap().clone();
    let mut manifest = format!(
        "schema_version = 1\n[plugin]\nid = '{PACK}'\nversion = '1.0.0'\napi = '1.1'\nhost = '>=0.2.18'\nname = 'Gallery'\n"
    );
    for id in ["active", "other", "broken", "motion", "mixed"] {
        manifest.push_str(&format!(
            "[[skin]]\nid = '{id}'\nname = '{id} card'\nfile = '{id}/{id}.toml'\n"
        ));
        let folder = path.join(id);
        fs::create_dir_all(folder.join("actors")).unwrap();
        let data = if id == "motion" {
            "skin_version = 2\n[[actor]]\nwho='agent:*'\nidle={file='actors/rest.png'}"
        } else if id == "mixed" {
            "skin_version = 2\n[colors]\npanel='#14243a'\n[background]\nfile='background.png'\n[motion]\nmovement=0.15"
        } else {
            "skin_version = 2\n[colors]\npanel='#14243a'\n[background]\nfile='background.png'"
        };
        fs::write(folder.join(format!("{id}.toml")), data).unwrap();
        let file = if id == "motion" {
            "actors/rest.png"
        } else {
            "background.png"
        };
        let mut png = png::Encoder::new(fs::File::create(folder.join(file)).unwrap(), 2, 2);
        png.set_color(png::ColorType::Rgba);
        png.write_header()
            .unwrap()
            .write_image_data(&[180; 16])
            .unwrap();
    }
    fs::write(path.join("bae-plugin.toml"), manifest).unwrap();
    runtime.load(&DirSource::new(path), Scope::User).unwrap();
    (dir, runtime)
}

#[test]
fn market_first_frame_loads_only_selected_color_and_motion() {
    if !crate::acceptance::in_child(
        "skins::tests::market_first_frame_loads_only_selected_color_and_motion",
        &[],
    ) {
        return;
    }
    let (_files, runtime) = install();
    from_plug_ins(&runtime);
    assert!(
        skin::plugged().is_empty(),
        "registration decoded unselected skins"
    );
    let mut prefs = Preferences::default();
    prefs.set(keys::SKIN, ACTIVE);
    prefs.set(keys::MOTION_SKIN, MOTION);
    settings::apply(&prefs);
    let first = theme::active_skin().unwrap();
    assert_eq!(first.skin.id, ACTIVE);
    assert_eq!(first.skin.colors.panel.to_array(), [20, 36, 58, 255]);
    assert!(first.skin.resources.background.is_some());
    let ready = skin::plugged();
    assert_eq!(ready.len(), 2);
    assert!(
        ready
            .iter()
            .any(|s| s.id == MOTION && s.resources.files.contains_key("actors/rest.png"))
    );
    let active = skin::selected(&prefs).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &active.resources,
        &first.skin.resources
    ));
}

#[test]
fn market_picker_ignores_bad_or_replaced_files() {
    if !crate::acceptance::in_child(
        "skins::tests::market_picker_ignores_bad_or_replaced_files",
        &[],
    ) {
        return;
    }
    let (dir, runtime) = install();
    from_plug_ins(&runtime);
    assert_eq!(skin::plugged_cards().1, [4, 2]);
    let stale = skin::pending_plugged().unwrap();
    from_plug_ins(&runtime);
    std::thread::spawn(stale).join().unwrap();
    assert!(skin::plugged().is_empty());
    let job = skin::pending_plugged().unwrap();
    fs::write(dir.path().join("broken/background.png"), b"broken").unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        receive.recv().unwrap();
        job();
    });
    let (ready, pending) = skin::plugged_cards();
    assert!(ready.is_empty());
    assert_eq!(pending, [4, 2]);
    send.send(()).unwrap();
    worker.join().unwrap();
    let (ready, pending) = skin::plugged_cards();
    assert_eq!(pending, [0, 0]);
    assert_eq!(ready.len(), 4);
    assert_eq!(ready.iter().filter(|s| s.has_motion()).count(), 2);
    assert_eq!(ready.iter().filter(|s| !s.motion_only()).count(), 3);
    assert!(
        ready
            .iter()
            .all(|s| s.name.ends_with(" card") && s.name != "broken card")
    );
    assert!(skin::pending_plugged().is_none());
    runtime.unload(PACK).unwrap();
    from_plug_ins(&runtime);
    assert_eq!(skin::plugged_cards().1, [0, 0]);
    assert!(skin::plugged().is_empty());
}
