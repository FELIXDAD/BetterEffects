//! CEP extension panels (`crate::cep`): an extension in the extension folder
//! is a Window ▸ Extensions item, and its panel docks and reports where it
//! is drawn (the shell puts the WebView there).

use std::fs;

use super::*;
use egui_kittest::kittest::Queryable as _;

fn check_webview_notice(h: &Ui) {
    let message = "Extension panels are not yet supported on Linux.";
    assert_eq!(
        bae_ui::i18n::translation(message),
        Some("Linux 版暂不支持扩展面板")
    );
    assert!(h.query_by_label(bae_ui::tr(message)).is_some());
}

/// A signed AE extension with a panel, in `<home>/data/CEP/extensions`.
fn write_extension(home: &Path, id: &str, name: &str) {
    let dir = home.join("data/CEP/extensions").join(format!("{id}.panel"));
    fs::create_dir_all(dir.join("CSXS")).unwrap();
    fs::write(dir.join("index.html"), "<p>panel</p>").unwrap();
    fs::write(
        dir.join("CSXS/manifest.xml"),
        r#"<ExtensionManifest ExtensionBundleId="bae.test" ExtensionBundleVersion="1.0">
  <ExtensionList><Extension Id="bae.test.panel"/></ExtensionList>
  <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[18.0,99.9]"/></HostList></ExecutionEnvironment>
  <DispatchInfoList><Extension Id="bae.test.panel"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>测试面板</Menu></UI>
  </DispatchInfo></Extension></DispatchInfoList>
</ExtensionManifest>"#.replace("bae.test", id).replace("测试面板", name),
    )
    .unwrap();
    bae_cep::signature::sign(&dir).unwrap();
}

#[test]
fn third_party_panel_names_in_chinese() {
    if !in_child(
        "acceptance::cep::third_party_panel_names_in_chinese",
        &[("BAE_LANG", "zh")],
    ) {
        return;
    }
    crate::i18n::init_from_env();
    let tmp = tempfile::tempdir().unwrap();
    let dirs = bae_platform::AppDirs::under_root(tmp.path());
    let scripts = dirs.data.join("Scripts/ScriptUI Panels");
    fs::create_dir_all(&scripts).unwrap();
    let names = [
        "Flow",
        "Motion",
        "Colors",
        "Text",
        "Render",
        "Saber",
        "Deep Glow",
        "Optical Flares",
    ];
    for (i, name) in names.iter().enumerate() {
        write_extension(tmp.path(), &format!("bae.panel{i}"), name);
        fs::write(
            scripts.join(format!("{name}.jsx")),
            "this.add('statictext', undefined, 'Demo');",
        )
        .unwrap();
    }
    let mut builder = AppBuilder::new();
    builder.insert_resource(dirs);
    let mut h = gui_with(Gui::with_app(crate::assemble_modules(builder).build()));
    assert_eq!(bae_ui::tr("Flow"), "流量");
    assert_eq!(bae_ui::tr("Text"), "文本");
    let tree = h.state().workspace.contributed_menus(&h.state().app);
    let items = tree.items();
    for name in names {
        for title in [name.to_owned(), format!("{name}.jsx")] {
            let (_, spec) = items
                .iter()
                .find(|(id, s)| {
                    id.starts_with("menu.window.")
                        && s.title == title
                        && s.params["id"]
                            .as_str()
                            .is_some_and(|p| p.starts_with("cep.") || p.starts_with("script"))
                })
                .unwrap();
            assert_eq!(spec.display_title(), title);
            let panel = bae_ui::PanelId::new(spec.params["id"].as_str().unwrap());
            h.state_mut()
                .workspace
                .dock_mut()
                .open_floating(panel.clone(), egui::vec2(380., 240.));
            settle(&mut h);
            assert!(!find_texts(&h, |t| t == name).is_empty(), "{title}");
            for action in ["Close", "Panel Menu"] {
                let label = bae_ui::a11y::context(&[name, bae_ui::tr(action)]);
                assert!(h.query_by_label(&label).is_some(), "{label}");
            }
            h.state_mut().workspace.dock_mut().close(&panel);
            settle(&mut h);
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn installed_extensions_only_start_from_their_own_bundle() {
    let tmp = tempfile::tempdir().unwrap();
    let mut builder = AppBuilder::new();
    builder.insert_resource(bae_platform::AppDirs::under_root(tmp.path()));
    let app = crate::assemble_modules(builder).build();
    let finder = app.resource::<Arc<crate::cep::Finder>>().unwrap();
    let extensions = app.resource::<Arc<crate::cep::Extensions>>().unwrap();
    let package = tmp.path().join("package");
    let mut folders = Vec::new();
    for id in ["first", "second"] {
        write_extension(&package, id, id);
        let folder = package
            .join("data/CEP/extensions")
            .join(format!("{id}.panel"));
        let xml = folder.join("CSXS/manifest.xml");
        let text = fs::read_to_string(&xml).unwrap().replace(
            "<UI>",
            "<Lifecycle><StartOn><Event>applicationActivate</Event></StartOn></Lifecycle><UI>",
        );
        fs::write(xml, text).unwrap();
        folders.push(folder);
    }
    finder.set_plugged(folders);
    let first = extensions
        .by_key(&crate::cep::key_of("first.panel"))
        .unwrap();
    let second = extensions
        .by_key(&crate::cep::key_of("second.panel"))
        .unwrap();
    assert_eq!(first.extension.start_on, ["applicationActivate"]);
    assert!(!first.starts_on("applicationActivate"));
    assert!(extensions.requested_by("first.panel", &first).is_some());
    assert!(extensions.requested_by("first.panel", &second).is_none());
    finder.set_plugged(Vec::new());
    assert!(!extensions.has(&first));
    assert!(extensions.requested_by("first.panel", &first).is_none());
}

#[test]
fn extensions_are_window_extensions_panels() {
    let tmp = tempfile::tempdir().unwrap();
    write_extension(tmp.path(), "bae.test", "测试面板");
    let key = format!(
        "cep.{}",
        "bae.test.panel"
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let mut builder = AppBuilder::new();
    builder.insert_resource(bae_platform::AppDirs::under_root(tmp.path()));
    let mut h = gui_with(Gui::with_app(crate::assemble_modules(builder).build()));
    // Without PlayerDebugMode its files are checked against its signature
    // on a thread of their own first.
    let trust = h
        .state()
        .app
        .resource::<Arc<crate::cep::Extensions>>()
        .unwrap()
        .by_key(&key)
        .unwrap()
        .trust
        .clone();
    while trust.get().is_none() {
        std::thread::yield_now();
    }
    assert_eq!(trust.get(), Some(&Ok(())));
    let item = h.state().menu_item(&format!("menu.window.{key}"));
    assert_eq!(item.path, ["Window", "Extensions"]);
    assert_eq!(item.title, "测试面板");
    assert!(item.enabled);
    assert!(h.state_mut().menu(&format!("menu.window.{key}")));
    settle(&mut h);
    assert!(
        h.state()
            .workspace
            .open_panels()
            .iter()
            .any(|p| p.as_str() == key),
        "{:?}",
        h.state().workspace.open_panels()
    );
    let frame = h
        .state()
        .app
        .resource::<Arc<crate::cep::Frame>>()
        .unwrap()
        .clone();
    let drawn = frame.take();
    if cfg!(target_os = "linux") {
        assert!(drawn.placements.is_empty());
        check_webview_notice(&h);
        return;
    }
    let placed = drawn
        .placements
        .iter()
        .find(|p| p.key == key)
        .expect("placed");
    assert!(
        placed.rect.width() > 50.0 && placed.rect.height() > 50.0,
        "{placed:?}"
    );

    // The page's flyout menu ends the panel's ☰ menu; a click is reported
    // with the item's id and label.
    let panel = placed.panel.clone();
    let flyout = bae_cep::menu::parse_xml(
        r#"<Menu><MenuItem Id="one" Label="First"/><MenuItem Label="---"/>
           <MenuItem Id="two" Label="Second" Checked="true"/></Menu>"#,
    )
    .unwrap();
    frame.set_flyout(&panel, flyout);
    frame.update_flyout(&panel, "First", false, false);
    let panel_menu = bae_ui::a11y::context(&["测试面板", "Panel Menu"]);
    let button = h.root().get_by_label(&panel_menu).rect().center();
    click_at(&mut h, button);
    assert!(h.query_by_label("First").is_some());
    // The menu lies over a part of the page, which leaves out just that part.
    let drawn = frame.take();
    let under = drawn.placements.iter().rfind(|p| p.key == key).unwrap();
    let menu = h.root().get_by_label("First").rect().center();
    assert!(
        !under.inert && under.over.iter().any(|r| r.contains(menu)),
        "{under:?}"
    );
    let size = [under.rect.width(), under.rect.height()].map(f64::from);
    let holes: Vec<_> = (under.over.iter())
        .map(|r| {
            [
                r.min.x - under.rect.min.x,
                r.min.y - under.rect.min.y,
                r.width(),
                r.height(),
            ]
        })
        .map(|r| r.map(f64::from))
        .collect();
    assert!(!crate::cep::without(size, &holes).is_empty(), "{under:?}");
    let second = h.root().get_by_label("     Second").rect().center();
    click_at(&mut h, second);
    settle(&mut h);
    let drawn = frame.take();
    assert!(drawn.menus.contains(&panel));
    assert_eq!(
        drawn.chosen,
        [(panel.clone(), "two".into(), "Second".into())]
    );

    let key_of_panel = key.clone();
    // Under a modal dialog the page stays in sight, without what the dialog lies over,
    // and takes nothing.
    super::key(&mut h, Modifiers::COMMAND, Key::N);
    assert!(dialog_open(&h));
    let under = frame.take().placements;
    let under = under.iter().rfind(|p| p.key == key_of_panel).unwrap();
    assert!(under.inert, "{under:?}");
    let window = egui::vec2(SIZE[0], SIZE[1]);
    assert!(
        under
            .over
            .iter()
            .all(|r| r.size() != under.rect.size() && r.size() != window),
        "{under:?}"
    );
    super::key(&mut h, Modifiers::NONE, Key::Escape);
    settle(&mut h);
    let after = frame.take().placements;
    let after = after.iter().rfind(|p| p.key == key_of_panel).unwrap();
    assert!(!after.inert && after.over.is_empty(), "{after:?}");

    // setWindowTitle names the tab.
    frame.set_title(&panel, "改过的标题".into());
    settle(&mut h);
    assert!(h.query_all_by_label("改过的标题").next().is_some());
    let extensions = h
        .state()
        .app
        .resource::<Arc<crate::cep::Extensions>>()
        .unwrap();
    let loaded = extensions.by_key(&key).unwrap();
    let page = crate::cep::PageInfo::new(
        extensions.clone(),
        Arc::new(crate::cep::HostCalls::new(|| {})),
    )
    .constants(&loaded);
    assert_eq!(page.extension_id, "bae.test.panel");
    assert!(page.host_environment.contains("\"appName\":\"AEFT\""));
    assert!(
        page.system_paths["extension"]
            .as_str()
            .unwrap()
            .ends_with("bae.test.panel")
    );
}

/// A key a page passes on (outside its text fields) runs BAE's shortcut:
/// Cmd/Ctrl+Z undoes.
#[test]
fn page_keys_run_shortcuts() {
    let mut h = gui();
    h.state_mut().dispatch(Invocation::with_params(
        "prim.create",
        serde_json::json!({ "path": "/KeyTest", "prim_type": "Comp" }),
    ));
    settle(&mut h);
    let made = |h: &Ui| {
        h.state()
            .stage()
            .prim(&"/KeyTest".parse().unwrap())
            .is_some()
    };
    assert!(made(&h));
    let mac = cfg!(target_os = "macos");
    for down in [true, false] {
        let press = bae_cep::bridge::KeyPress {
            code: "KeyZ".into(),
            down,
            repeat: false,
            alt: false,
            ctrl: !mac,
            shift: false,
            meta: mac,
        };
        let events = crate::cep::page_key_events(&press).unwrap();
        send_batch(&mut h, events.to_vec());
    }
    settle(&mut h);
    assert!(!made(&h));
}

/// A `ModalDialog` extension opens as a modal dialog, as in AE: its menu
/// name in the title bar, the page at the manifest's size below it, BAE
/// blocked behind it until it closes.
#[test]
fn modal_dialog_extensions_open_as_modal_dialogs() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("data/CEP/extensions/bae.test.modal");
    fs::create_dir_all(dir.join("CSXS")).unwrap();
    fs::write(dir.join("index.html"), "<p>modal</p>").unwrap();
    fs::write(
        dir.join("CSXS/manifest.xml"),
        r#"<ExtensionManifest ExtensionBundleId="bae.test.modal" ExtensionBundleVersion="1.0">
  <ExtensionList><Extension Id="bae.test.modal.dialog"/></ExtensionList>
  <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[18.0,99.9]"/></HostList></ExecutionEnvironment>
  <DispatchInfoList><Extension Id="bae.test.modal.dialog"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>ModalDialog</Type><Menu>模态测试</Menu>
      <Geometry><Size><Height>200</Height><Width>320</Width></Size></Geometry></UI>
  </DispatchInfo></Extension></DispatchInfoList>
</ExtensionManifest>"#,
    )
    .unwrap();
    bae_cep::signature::sign(&dir).unwrap();
    let key = crate::cep::key_of("bae.test.modal.dialog");
    let mut builder = AppBuilder::new();
    builder.insert_resource(bae_platform::AppDirs::under_root(tmp.path()));
    let mut h = gui_with(Gui::with_app(crate::assemble_modules(builder).build()));
    let trust = h
        .state()
        .app
        .resource::<Arc<crate::cep::Extensions>>()
        .unwrap()
        .by_key(&key)
        .unwrap()
        .trust
        .clone();
    while trust.get().is_none() {
        std::thread::yield_now();
    }
    let item = h.state().menu_item(&format!("menu.window.{key}"));
    assert_eq!(item.path, ["Window", "Extensions"]);
    assert!(h.state_mut().menu(&format!("menu.window.{key}")));
    settle(&mut h);
    assert!(h.state().workspace.modal_open(h.state().app.resources()));
    assert!(
        !h.state()
            .workspace
            .open_panels()
            .iter()
            .any(|p| p.as_str() == key),
        "not a panel"
    );
    // The title bar names it (as does its Window ▸ Extensions item).
    assert_eq!(h.query_all_by_label("模态测试").count(), 2);
    let frame = h
        .state()
        .app
        .resource::<Arc<crate::cep::Frame>>()
        .unwrap()
        .clone();
    let drawn = frame.take();
    if cfg!(target_os = "linux") {
        assert!(drawn.placements.is_empty());
        check_webview_notice(&h);
    } else {
        let placed = drawn
            .placements
            .iter()
            .find(|p| p.key == key)
            .expect("placed");
        assert_eq!(placed.rect.size(), egui::vec2(320.0, 200.0));
        assert!(placed.over.is_empty() && !placed.inert, "{placed:?}");
        assert_eq!(frame.modal_panel(), Some(placed.panel.clone()));
    }

    // The title bar's close button closes it.
    let close = h
        .root()
        .get_by_label(crate::i18n::tr("Close Window"))
        .rect()
        .center();
    click_at(&mut h, close);
    settle(&mut h);
    assert!(!h.state().workspace.modal_open(h.state().app.resources()));
    assert_eq!(frame.modal_panel(), None);
}

fn run_linux_sample(kind: &str) {
    use bae_market::{Done, Origin, Store};
    use bae_plugin::{PluginRuntime, plugin_dirs};
    use bae_ui::data::{Entry, PREFIX};
    let temp = tempfile::tempdir().unwrap();
    let mut dirs = bae_platform::AppDirs::under_root(temp.path());
    dirs.bundled_plugins = None;
    dirs.create_all().unwrap();
    let store = Store::new(&dirs);
    let locations = plugin_dirs(&dirs);
    let mut builder = AppBuilder::new();
    builder.insert_resource(dirs);
    let mut app = crate::assemble_modules(builder).build();
    bae_plugin::data::set_reader(bae_ui_motion::data::read);
    let runtime = app.resource::<PluginRuntime>().unwrap().clone();
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples");
    let samples = PathBuf::from(std::env::var_os("EXAMPLE_FILES").unwrap());
    let tools = app
        .resource::<bae_ui_motion::tools::SharedTools>()
        .unwrap()
        .clone();
    let spaces = app.registry::<bae_ui::WorkspacePreset>();
    let maps = app.registry::<bae_ui::Keymap>();
    let install = |source: &Path| {
        let st = store
            .stage(source)
            .unwrap_or_else(|e| panic!("stage {source:?}: {e:?}"));
        let id = st.id().to_owned();
        let ask = st.ask();
        assert_eq!(
            store.install(st, Origin::File, ask.as_ref().map(|a| a.approval.as_str())),
            Ok(Done::Installed),
            "{id}"
        );
        runtime.search_again(&locations);
        assert!(
            runtime.with_host(|h| h.get(&id).is_some()),
            "{id}: {:?}",
            runtime.problems()
        );
        id
    };
    let remove = |id: &str| {
        store.remove(id).unwrap();
        runtime.search_again(&locations);
        assert!(runtime.with_host(|h| h.get(id).is_none()));
    };
    if kind == "bspline" {
        let id = install(&examples.join("bspline"));
        assert!(tools.lock().selected_pen().is_none());
        let choices = tools.lock().pen_choices();
        assert_eq!(choices.len(), 1);
        let chosen = &choices[0].0;
        tools.lock().choose_pen(Some(chosen));
        assert_eq!(tools.lock().selected_pen(), Some(chosen.as_str()));
        assert!(store.enable(&id, false).unwrap());
        runtime.search_again(&locations);
        assert!(tools.lock().selected_pen().is_none());
        assert!(store.enable(&id, true).unwrap());
        runtime.search_again(&locations);
        assert_eq!(tools.lock().pen_choices().len(), 1);
        remove(&id);
        assert!(tools.lock().pen_choices().is_empty());
        println!("PASSED replacement: install, select, disable, re-enable, remove");
        return;
    }
    if kind != "panel-align" {
        let path = samples.join(kind);
        let id = install(&path);
        let entry = runtime.with_host(|h| {
            let pkg = &h.get(&id).unwrap().package;
            assert_eq!(pkg.data.len(), 1);
            let d = &pkg.manifest.data[0];
            assert_eq!(d.kind, kind);
            Entry {
                id: format!("{PREFIX}{id}.{}", d.id),
                kind: d.kind.clone(),
                name: d.name.clone(),
                category: d.category.clone().unwrap_or_default(),
                path: pkg.root.as_ref().unwrap().join(&d.file),
                payload: pkg.data[0].clone(),
            }
        });
        assert!(entry.path.is_file());
        bae_ui_motion::data::publish(vec![entry.clone()], &spaces, &maps, "en");
        let entries = bae_ui::data::installed();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, kind);
        if kind == "workspace" {
            assert!(spaces.get(&entry.id).is_some());
        }
        if kind == "keymap" {
            assert!(maps.get(&entry.id).is_some());
        }
        remove(&id);
        bae_ui_motion::data::publish(vec![], &spaces, &maps, "en");
        assert!(bae_ui::data::installed().is_empty());
        assert!(!entry.path.exists());
        assert!(spaces.get(&entry.id).is_none() && maps.get(&entry.id).is_none());
        println!("PASSED file: {kind} installation, reader, UI registration, removal");

        assert!(store.all().is_empty());
        return;
    }
    let id = install(&examples.join("panel-align"));
    let key = format!("extension.{}.panel-align", crate::cep::key_of(&id));
    let mut h = gui_with(Gui::with_app(app));
    assert!(h.state_mut().menu(&format!("menu.window.{key}")));
    settle(&mut h);
    check_webview_notice(&h);
    let frame = h.state().app.resource::<Arc<crate::cep::Frame>>().unwrap();
    assert!(frame.take().placements.is_empty());
    println!("PASSED BAE panel: opened from Window menu with no WebView placement");
}

#[test]
fn linux_market_sample_bspline() {
    run_linux_sample("bspline");
}

#[test]
fn linux_market_sample_panel_align() {
    run_linux_sample("panel-align");
}

#[test]
fn linux_market_sample_workspace() {
    run_linux_sample("workspace");
}

#[test]
fn linux_market_sample_keymap() {
    run_linux_sample("keymap");
}

#[test]
fn linux_market_sample_composition_preset() {
    run_linux_sample("composition-preset");
}

#[test]
fn linux_market_sample_output_preset() {
    run_linux_sample("output-preset");
}

#[test]
fn linux_market_sample_brush() {
    run_linux_sample("brush");
}

#[test]
fn linux_market_sample_lut() {
    run_linux_sample("lut");
}

#[test]
fn linux_market_sample_essential_graphics() {
    run_linux_sample("essential-graphics");
}

#[test]
fn linux_market_sample_language() {
    run_linux_sample("language");
}

#[test]
fn linux_market_sample_plugin_names() {
    run_linux_sample("plugin-names");
}

#[test]
fn linux_market_sample_easing() {
    run_linux_sample("easing");
}

#[test]
fn linux_market_sample_expression() {
    run_linux_sample("expression");
}

#[test]
fn linux_market_sample_text_style() {
    run_linux_sample("text-style");
}

#[test]
fn linux_market_sample_palette() {
    run_linux_sample("palette");
}

#[test]
fn linux_market_sample_picture() {
    run_linux_sample("picture");
}

#[test]
fn linux_market_sample_video() {
    run_linux_sample("video");
}

#[test]
fn linux_market_sample_sound_effect() {
    run_linux_sample("sound-effect");
}

#[test]
fn linux_market_sample_music() {
    run_linux_sample("music");
}

#[test]
fn linux_market_sample_model() {
    run_linux_sample("model");
}

#[test]
fn linux_market_sample_graphic() {
    run_linux_sample("graphic");
}

#[test]
fn linux_market_sample_tutorial() {
    run_linux_sample("tutorial");
}
