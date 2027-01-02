//! Restored panels must still be approved, installed, and enabled.

use std::fs;
use std::time::{Duration, Instant};

use super::*;
use bae_market::{Market, Origin, Source};
use bae_platform::AppDirs;
use bae_ui_motion::scripts::{Plugged, ScriptMenus};

const ID: &str = "org.example.panels";

fn install(market: &Market, folder: &Path, version: &str) {
    fs::create_dir_all(folder).unwrap();
    super::cep::write_extension(folder, ID, "Sample CEP");
    fs::write(
        folder.join("tools.jsx"),
        "this.add('statictext', [4,4,160,26], 'Sample ready');",
    )
    .unwrap();
    let manifest = format!(
        r#"schema_version = 1
[plugin]
id = "{ID}"
version = "{version}"
api = "1.1"
host = ">={}"
name = "Sample panels"
[[ae_extension]]
id = "sample"
name = "Sample CEP"
folder = "data/CEP/extensions/{ID}.panel"
[[ae_script]]
id = "tools"
name = "Sample script"
file = "tools.jsx"
panel = true
"#,
        bae_platform::VERSION
    );
    fs::write(folder.join("bae-plugin.toml"), manifest).unwrap();
    let staged = market.store.stage(folder).unwrap();
    let approval = staged.ask().unwrap().approval;
    market
        .store
        .install(staged, Origin::File, Some(&approval))
        .unwrap();
}

fn boot(dirs: &AppDirs, layout: WorkbenchState, withdrawn: bool) -> Ui {
    let mut builder = AppBuilder::new();
    builder.insert_resource(dirs.clone());
    let mut app = crate::assemble_modules(builder).build();
    let runtime = app.resource::<bae_plugin::PluginRuntime>().unwrap().clone();
    Market::new(dirs, Source::bae()).before_loading(&runtime);
    if withdrawn {
        runtime.withdraw(ID);
    }
    bae_plugin::load_installed(&app);
    let scripts = runtime.ae_scripts().into_iter().map(|file| Plugged {
        id: format!("{}/{}", file.plugin, file.id),
        name: file.name,
        path: file.path,
        panel: file.panel,
    });
    app.resource::<ScriptMenus>()
        .unwrap()
        .set_plugged(scripts.collect());
    app.resource::<Arc<crate::cep::Finder>>()
        .unwrap()
        .set_plugged(runtime.ae_extensions());
    let service = bae_ui_market::Service::start(dirs, Source::bae(), Some(runtime), |_| {});
    app.insert_resource(service as Arc<dyn bae_ui::panel::reopen::PanelChecks>);
    let mut gui = Gui::with_app(app);
    gui.workspace = Workspace::new(&mut gui.app, layout);
    gui_with(gui)
}

fn expect(h: &mut Ui, key: &str, blocked: Option<&str>) {
    let start = Instant::now();
    loop {
        frame(h);
        let drawn = h
            .state()
            .app
            .resource::<Arc<crate::cep::Frame>>()
            .unwrap()
            .take();
        let text = |s: &str| !find_texts(h, |t| t == s).is_empty();
        let active = if key.starts_with("cep.") {
            drawn.placements.iter().any(|p| p.key == key)
        } else {
            text("Sample ready")
        };
        if let Some(reason) = blocked {
            assert!(!active, "{key} ran despite {reason}");
            if text(bae_ui::tr(reason)) {
                return;
            }
        } else if active {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "did not reach {blocked:?} for {key}"
        );
        std::thread::yield_now();
    }
}

#[test]
fn market_panels_reopen_only_the_approved_files_saved_in_the_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under_root(tmp.path().join("home"));
    dirs.create_all().unwrap();
    let market = Market::new(&dirs, Source::bae());
    install(&market, &tmp.path().join("first"), "1.0.0");
    let keys = [
        #[cfg(not(target_os = "linux"))]
        crate::cep::key_of(&format!("{ID}.panel")),
        format!("scriptui.market.{ID}/tools"),
    ];
    let layouts = keys.each_ref().map(|key| {
        let mut h = boot(&dirs, WorkbenchState::default(), false);
        assert!(h.state_mut().menu(&format!("menu.window.{key}")));
        expect(&mut h, key, None);
        h.state_mut().workspace.workbench().save_workspace();
        let saved = serde_json::to_vec(&h.state_mut().workspace.state()).unwrap();
        drop(h);
        let layout: WorkbenchState = serde_json::from_slice(&saved).unwrap();
        expect(&mut boot(&dirs, layout.clone(), false), key, None);
        layout
    });
    market.store.enable(ID, false).unwrap();
    expect(
        &mut boot(&dirs, layouts[0].clone(), false),
        &keys[0],
        Some("This plug-in is disabled."),
    );
    market.store.enable(ID, true).unwrap();
    expect(
        &mut boot(&dirs, layouts.last().unwrap().clone(), true),
        keys.last().unwrap(),
        Some("This plug-in was withdrawn."),
    );
    install(&market, &tmp.path().join("second"), "1.1.0");
    for (key, saved) in keys.iter().zip(&layouts) {
        expect(&mut boot(&dirs, saved.clone(), false), key, None);
        assert_eq!(saved.panels[key], serde_json::json!({"market_panel": ID}));
    }
    // A changed file in an approved folder is not an approved update.
    let folder = market.store.get(ID).unwrap().path;
    fs::write(folder.join("tools.jsx"), "throw Error('must never run');").unwrap();
    for (key, saved) in keys.iter().zip(layouts) {
        expect(
            &mut boot(&dirs, saved, false),
            key,
            Some("Reinstall this plug-in to verify its files."),
        );
    }
}
