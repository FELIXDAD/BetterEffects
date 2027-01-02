//! The panel, used as a user does: found, asked, installed, switched off, removed.

use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bae_app::Resources;
use bae_market::catalog::sign;
use bae_market::{Source, Store, enter, pack};
use bae_model::{AuthorId, Stage};
use bae_platform::AppDirs;
use bae_ui::dialog::DialogHost as _;
use bae_ui::panel::PanelRequests;
use bae_ui::{Panel as _, PanelContext, PanelId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};

use crate::panel::MarketPanel;
use crate::service::Service;

const SEED: [u8; 32] = [7; 32];

/// Serves the files of `folder`.
fn serve(folder: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let first = lines.next().unwrap_or_default();
            let _ = lines.take_while(|l| !l.is_empty()).count();
            let name = first
                .split(' ')
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/');
            // (`a/b.moved` says where `a/b` is.)
            let moved = fs::read_to_string(folder.join(format!("{name}.moved")));
            let (code, body) = match (moved, fs::read(folder.join(name))) {
                (Ok(to), _) => (format!("302 Found\r\nLocation: {to}"), Vec::new()),
                (_, Ok(body)) => ("200 OK".to_owned(), body),
                (_, Err(_)) => ("404 Not Found".to_owned(), Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = (&stream).write_all(head.as_bytes());
            let _ = (&stream).write_all(&body);
        }
    });
    url
}

struct App {
    panel: MarketPanel,
    resources: Resources,
    stage: Stage,
    author: AuthorId,
    service: Arc<Service>,
    dirs: AppDirs,
    /// What the panel asked the rest of BAE for.
    asked: Vec<bae_ui::Invocation>,
}

impl App {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let (id, mut requests) = (PanelId::new(crate::PANEL), PanelRequests::default());
        let mut cx = PanelContext::new(
            &id,
            "Plug-in Market",
            &self.stage,
            &self.author,
            &self.resources,
            &mut requests,
        );
        self.panel.ui(ui, &mut cx);
        crate::Host.ui(ui.ctx(), &mut cx);
        self.asked.append(&mut requests.invocations);
    }

    fn store(&self) -> Store {
        Store::new(&self.dirs)
    }
}

/// The market with two of our own plug-ins: one with code, one without.
fn open(root: &Path) -> Harness<'static, App> {
    open_with(root, false, false)
}

/// Where BAE has the one of the two that is `built_in`.
const OURS: &str = "app/market/built-in/org.bae.halftone";
/// Its package, where BAE did not unpack it yet.
const PACKED: &str = "app/market/packages/org.bae.halftone-1.0.0.baeplugin";

/// The same; `shipped`: it is what BAE came with, and nobody has one on the net yet; `built_in`:
/// the one without code is there without being installed.
fn open_with(root: &Path, shipped: bool, built_in: bool) -> Harness<'static, App> {
    let market = root.join("market");
    let author = Store::new(&AppDirs::under_root(root.join("author")));
    for name in ["halftone", "stagger"] {
        let plugin = Path::new(env!("CARGO_MANIFEST_DIR"));
        let staged = author
            .stage(&plugin.join("../../plugins/market").join(name))
            .unwrap();
        let packed = pack(&staged, &root.join(format!("{name}.baeplugin"))).unwrap();
        enter(
            &staged,
            &packed.file,
            None,
            true,
            &[],
            &market,
            "2026-12-28",
        )
        .unwrap();
    }
    publish(&market, 1);
    let mut dirs = AppDirs::under_root(root.join("home"));
    if shipped {
        let app = root.join("app");
        dirs.bundled_plugins = Some(app.join("Plug-ins"));
        fs::create_dir_all(&app).unwrap();
        fs::rename(&market, app.join("market")).unwrap();
        fs::remove_dir_all(app.join("market/pictures")).unwrap();
        fs::create_dir_all(market.join("entries")).unwrap();
    }
    // (Before there is a window: it looks at once.)
    if built_in {
        let staged = author.stage(&root.join(PACKED)).unwrap();
        let ours = root.join(OURS);
        fs::create_dir_all(ours.parent().unwrap()).unwrap();
        (author.install(staged, bae_market::Origin::File, None)).unwrap();
        fs::rename(author.get("org.bae.halftone").unwrap().path, &ours).unwrap();
        fs::remove_file(root.join(PACKED)).unwrap();
    }
    let site = serve(market.clone());
    repository(&author, root, &market);
    let source = Source {
        name: "test".into(),
        addresses: vec![format!("{site}/catalog.signed")],
        keys: vec![bae_update::signature::public_key(SEED)],
        github: site,
    };
    let service = Service::start(&dirs, source, None, |_| {});
    let mut resources = Resources::default();
    resources.insert(service.clone());
    let app = App {
        panel: MarketPanel::new(None),
        resources,
        stage: Stage::new(),
        author: AuthorId::new("user:test").unwrap(),
        service,
        dirs,
        asked: Vec::new(),
    };
    Harness::builder()
        .with_size([1060.0, 720.0])
        .with_max_steps(1)
        .build_ui_state(
            |ui, app: &mut App| {
                if !bae_ui::testing::first_pass_installs_fonts(ui.ctx()) {
                    app.ui(ui);
                }
            },
            app,
        )
}

/// Signs what is listed in the folder.
fn publish(market: &Path, number: u64) {
    let entries: Vec<serde_json::Value> = (fs::read_dir(market.join("entries")).unwrap())
        .map(|e| serde_json::from_slice(&fs::read(e.unwrap().path()).unwrap()).unwrap())
        .collect();
    let json = serde_json::json!({
        "format": 1, "number": number, "published": "2026-12-28", "plugins": entries, "withdrawn": {},
    });
    let text = sign(&json.to_string(), number, SEED);
    fs::write(market.join("catalog.signed"), text).unwrap();
}

/// A version of a preset, and the catalog with it.
fn soft(root: &Path, version: &str, number: u64) {
    let (market, plugin) = (root.join("market"), root.join(format!("soft-{version}")));
    fs::create_dir_all(&plugin).unwrap();
    let toml = format!(
        "schema_version = 1\n[plugin]\nid = \"com.example.soft\"\nversion = \"{version}\"\napi = \"1.0\"\nname = \"Soft\"\ndescription = \"Softens.\"\nauthors = [\"Someone\"]\nlicense = \"MIT\"\n[market]\ncategory = \"motion\"\nrepository = \"https://github.com/someone/soft\"\ncover = \"cover.png\"\n[[preset]]\nid = \"soft\"\nname = \"Soft\"\nfile = \"soft.baepreset\"\n"
    );
    fs::write(plugin.join("bae-plugin.toml"), toml).unwrap();
    for name in ["cover.png", "LICENSE", "soft.baepreset"] {
        fs::write(plugin.join(name), "{}").unwrap();
    }
    fs::create_dir_all(plugin.join("locales")).unwrap();
    let zh = "[plugin]\nname = \"柔\"\n[preset.soft]\nname = \"柔\"\n";
    fs::write(plugin.join("locales/zh-CN.toml"), zh).unwrap();
    let author = Store::new(&AppDirs::under_root(root.join("author")));
    let staged = author.stage(&plugin).unwrap();
    let packed = pack(&staged, &root.join("soft.baeplugin")).unwrap();
    enter(
        &staged,
        &packed.file,
        None,
        true,
        &[],
        &market,
        "2026-12-28",
    )
    .unwrap();
    publish(&market, number);
}

/// A plug-in with a script in `someone/tidy` that is not in the market.
fn repository(author: &Store, root: &Path, market: &Path) {
    release(author, root, market, "1.0.0", "");
}

fn release(author: &Store, root: &Path, market: &Path, version: &str, extra: &str) {
    let plugin = root.join("tidy");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("main.js"), "export function go() {}").unwrap();
    let toml = "schema_version = 1\n[plugin]\nid = \"com.example.tidy\"\nversion = \"1.0.0\"\napi = \"1.0\"\nname = \"Tidy\"\n[script]\nentry = \"main.js\"\n[[automation]]\nid = \"go\"\nname = \"Go\"\nentry = \"go\"\n";
    fs::write(
        plugin.join("bae-plugin.toml"),
        toml.replace("1.0.0", version) + extra,
    )
    .unwrap();
    let releases = market.join("someone/tidy/releases");
    let files = releases.join(format!("download/v{version}"));
    fs::create_dir_all(&files).unwrap();
    fs::create_dir_all(releases.join("tag")).unwrap();
    pack(&author.stage(&plugin).unwrap(), &files).unwrap();
    fs::write(releases.join(format!("tag/v{version}")), "a page").unwrap();
    let page = format!("/someone/tidy/releases/tag/v{version}");
    fs::write(releases.join("latest.moved"), page).unwrap();
}

/// Draws until `there` holds: what is asked for is done on other threads.
fn until(
    h: &mut Harness<'static, App>,
    what: &str,
    there: impl Fn(&Harness<'static, App>) -> bool,
) {
    let began = Instant::now();
    loop {
        h.step();
        if there(h) {
            h.step();
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    // (What it changed is drawn in the next one.)
    h.step();
}

#[test]
fn motion_license_does_not_take_the_install_button() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let market = root.join("market");
    let plugin = root.join("glide");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("bae-plugin.toml"),
        r#"schema_version = 1
[plugin]
id = "org.example.glide"
version = "1.0.0"
api = "1.1"
host = ">=0.2.18"
name = "Glide"
description = "Companions."
authors = ["Example"]
license = "LicenseRef-Glide"
[market]
category = "motion"
repository = "https://github.com/example/glide"
cover = "cover.png"
[[skin]]
id = "glide"
name = "Glide"
file = "glide.toml"
"#,
    )
    .unwrap();
    fs::write(
        plugin.join("glide.toml"),
        "skin_version = 2\n[motion]\nmovement = 0.18\n",
    )
    .unwrap();
    fs::write(plugin.join("cover.png"), "{}").unwrap();
    fs::write(plugin.join("LICENSE"), "# Companion terms\nThe last line.").unwrap();
    let author = Store::new(&AppDirs::under_root(root.join("author")));
    let staged = author.stage(&plugin).unwrap();
    let packed = pack(&staged, &root.join("glide.baeplugin")).unwrap();
    enter(
        &staged,
        &packed.file,
        None,
        true,
        &[],
        &market,
        "2026-12-28",
    )
    .unwrap();

    let mut h = open(root);
    h.state_mut().panel.search = "Glide".into();
    until(&mut h, "the motion card", |h| {
        h.query_by_label("Glide").is_some()
    });
    let place = "Will be in Preferences > Appearance > Response Motion";
    assert!(h.query_by_label(place).is_some(), "motion card destination");
    click(&mut h, "Glide");
    assert!(
        h.query_by_label(place).is_some(),
        "motion details destination"
    );
    assert!(h.query_by_label_contains("LicenseRef").is_none());
    h.get_by_label("See license file").click();
    let mut links = Vec::new();
    for _ in 0..3 {
        h.step();
        for command in &h.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                links.push(open.url.clone());
            }
        }
    }
    assert_eq!(links, ["https://github.com/example/glide"]);
    assert_eq!(
        crate::cards::offer(&h.state().service, "org.example.glide"),
        crate::cards::Offer::Install
    );
    click(&mut h, "Install Glide");
    until(&mut h, "the installed skin", |h| {
        h.state().store().get("org.example.glide").is_ok()
    });
    until(&mut h, "read the title from disk", |h| {
        h.query_by_label("Companion terms").is_some()
    });
    click(&mut h, "Companion terms");
    assert!(h.query_by_label_contains("The last line.").is_some());
}

#[test]
fn the_guide_for_authors_is_one_click_away() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    h.step();
    let button = h.get_by_label("Submit a Plug-in");
    // (Below the kinds, whatever is on the list.)
    assert!(button.rect().top() > h.get_by_label("Installed").rect().bottom());
    button.click();
    let mut opened = Vec::new();
    for _ in 0..3 {
        h.step();
        for command in &h.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                opened.push(open.url.clone());
            }
        }
    }
    assert_eq!(opened, [bae_platform::links::plug_in_guide("en")]);
}

#[test]
fn one_click_installs_and_what_carries_code_is_asked_about() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Install Halftone").is_some()
    });
    click(&mut h, "Install Halftone");
    until(&mut h, "Halftone installed", |h| {
        h.query_by_label("Install Halftone").is_none() && h.state().service.state().jobs.is_empty()
    });
    until(&mut h, "where it is", |h| {
        let said = h
            .state()
            .asked
            .iter()
            .filter_map(|a| a.params["text"].as_str());
        said.eq(["“Halftone” is installed: Effect > Stylize."])
    });
    assert!(h.state().store().get("org.bae.halftone").is_ok());

    // Details and the list share the confirmation. Keeping it must leave it installed.
    click(&mut h, "Halftone");
    click(&mut h, "Uninstall... Halftone");
    assert!(h.query_by_label("Uninstall Halftone?").is_some());
    click(&mut h, "Keep");
    assert!(h.query_by_label("Uninstall... Halftone").is_some());
    assert!(h.state().store().get("org.bae.halftone").is_ok());
    click(&mut h, "Back");

    // A script: what it could do is said first, and nothing is there until then.
    click(&mut h, "Install Stagger Layers");
    until(&mut h, "the question", |h| {
        h.query_by_label("Allow and Install").is_some()
    });
    assert!(
        h.query_by_label_contains("Edit the project, including writing expressions")
            .is_some()
    );
    assert!(h.state().store().get("org.bae.stagger").is_err());
    click(&mut h, "Cancel");
    until(&mut h, "no question", |h| {
        h.query_by_label("Install Stagger Layers").is_some()
    });
    assert!(h.state().store().get("org.bae.stagger").is_err());
    click(&mut h, "Install Stagger Layers");
    until(&mut h, "the question again", |h| {
        h.query_by_label("Allow and Install").is_some()
    });
    click(&mut h, "Allow and Install");
    until(&mut h, "Stagger Layers installed", |h| {
        h.state().store().get("org.bae.stagger").is_ok()
            && h.state().service.state().jobs.is_empty()
    });

    // Installed: switched off, then removed with a second click.
    click(&mut h, "Installed");
    until(&mut h, "the list", |h| {
        h.query_by_label("Enabled Halftone").is_some()
    });
    // By kinds: it opens with the one most of it is of, and what is found is found everywhere.
    let shown = |h: &Harness<'static, App>, name: &str| {
        h.query_by_label(&format!("Enabled {name}")).is_some()
    };
    assert!(!shown(&h, "Stagger Layers"));
    click(&mut h, "All");
    assert!(shown(&h, "Halftone") && shown(&h, "Stagger Layers"));
    h.state_mut().panel.search = "stagger".into();
    h.step();
    assert!(!shown(&h, "Halftone") && shown(&h, "Stagger Layers"));
    h.state_mut().panel.search = "no such thing".into();
    h.step();
    assert!(!shown(&h, "Halftone") && !shown(&h, "Stagger Layers"));
    h.state_mut().panel.search.clear();
    h.step();
    let service = h.state().service.clone();
    service.pin("org.bae.stagger", true);
    until(&mut h, "it is written down", |h| {
        h.state().store().pinned().contains("org.bae.stagger")
    });
    let state = h.state().panel.save_state().unwrap();
    assert_eq!(
        (&state["mine"], &state["order"]),
        (&"all".into(), &"name".into())
    );

    click(&mut h, "Enabled Halftone");
    until(&mut h, "switched off", |h| {
        let there = h.state().store().get("org.bae.halftone");
        there.is_ok_and(|p| !p.enabled)
    });
    click(&mut h, "Uninstall... Halftone");
    assert!(h.state().store().get("org.bae.halftone").is_ok());
    click(&mut h, "Uninstall Halftone");
    until(&mut h, "removed", |h| {
        h.state().store().get("org.bae.halftone").is_err()
    });
}

#[test]
fn without_a_connection_there_is_what_bae_came_with() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open_with(root.path(), true, false);
    until(&mut h, "how old it is", |h| {
        h.query_by_label_contains("This is the list of 2026-12-28.")
            .is_some()
    });
    assert!(h.query_by_label("Install Halftone").is_some());
    let cover = {
        let state = h.state().service.state();
        let catalog = state.catalog.clone().unwrap();
        catalog.get("org.bae.halftone").unwrap().cover.clone()
    };
    let service = h.state().service.clone();
    until(&mut h, "its picture", |_| {
        let picture = service.picture(cover.as_ref().unwrap());
        assert!(!matches!(picture, crate::service::Picture::Failed));
        matches!(picture, crate::service::Picture::Ready(..))
    });
    click(&mut h, "Install Halftone");
    until(&mut h, "Halftone installed", |h| {
        h.state().store().get("org.bae.halftone").is_ok()
            && h.state().service.state().jobs.is_empty()
    });
    click(&mut h, "Installed");
    until(&mut h, "the list", |h| {
        h.query_by_label("Enabled Halftone").is_some()
    });
    click(&mut h, "Enabled Halftone");
    until(&mut h, "switched off", |h| {
        let there = h.state().store().get("org.bae.halftone");
        there.is_ok_and(|p| !p.enabled)
    });
    click(&mut h, "Uninstall... Halftone");
    click(&mut h, "Uninstall Halftone");
    until(&mut h, "removed", |h| {
        h.state().store().get("org.bae.halftone").is_err()
    });

    // Somebody answers again: what they have takes its place.
    soft(root.path(), "1.0.0", 2);
    click(&mut h, "All Plug-ins");
    click(&mut h, "Try Again");
    until(&mut h, "the new one", |h| {
        h.query_by_label("Install Soft").is_some()
    });
    assert!(h.query_by_label_contains("This is the list of").is_none());
}

/// Our own effects are there without a click: each card says where, and goes there.
#[test]
fn what_comes_with_bae_says_where_it_is() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open_with(root.path(), true, true);
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Halftone").is_some()
    });
    assert!(h.query_by_label("Install Halftone").is_none());
    let will = "Will be in Animation > Script Tools";
    assert!(h.query_by_label(will).is_some(), "of what is not installed");
    let service = h.state().service.clone();
    let cover = {
        let catalog = service.state().catalog.clone().unwrap();
        catalog.get("org.bae.halftone").unwrap().cover.clone()
    };
    until(&mut h, "its picture", |_| {
        let picture = service.picture(cover.as_ref().unwrap());
        assert!(!matches!(picture, crate::service::Picture::Failed));
        matches!(picture, crate::service::Picture::Ready(..))
    });
    // (Where BAE was unpacked over an older one, the package that one came with is still there.)
    let packed = root.path().join("halftone.baeplugin");
    fs::copy(packed, root.path().join(PACKED)).unwrap();
    service.check_now();
    until(&mut h, "another look", |h| {
        !h.state().service.state().looking
    });
    assert_eq!(h.query_all_by_label("Halftone").count(), 1);
    assert!(h.query_by_label("Install Halftone").is_none());
    click(&mut h, "Effect > Stylize");
    let asked = h.state_mut().asked.pop().unwrap();
    assert_eq!(asked.id, "window.panel");
    assert_eq!(asked.params["search"], "Halftone");
    // (No layer is selected: that is all that is said.)
    click(&mut h, "Add to Layer Halftone");
    let asked = h.state_mut().asked.pop().unwrap();
    assert_eq!(asked.params["text"], "Select a layer first.");
    assert!(h.query_by_label("Report a Problem").is_none());

    // It is switched off and on, and never removed.
    click(&mut h, "Halftone");
    until(&mut h, "its page", |h| {
        h.query_by_label("Report a Problem").is_some()
    });
    assert!(h.query_by_label("Uninstall... Halftone").is_none());
    click(&mut h, "Disable Halftone");
    until(&mut h, "switched off", |h| {
        h.query_by_label("Effect > Stylize").is_none()
    });
    assert!(root.path().join(OURS).is_dir());
    click(&mut h, "Back");
    click(&mut h, "Enable Halftone");
    until(&mut h, "on again", |h| {
        h.query_by_label("Effect > Stylize").is_some()
    });
}

#[test]
fn new_versions_come_by_themselves_when_nothing_goes_on() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    let service = h.state().service.clone();
    let version = |h: &Harness<'static, App>| {
        let there = h.state().store().get("com.example.soft").ok()?;
        Some(there.record.version.to_string())
    };
    // (One look at a time: another is only asked for when that is over.)
    let calm = |h: &mut Harness<'static, App>| {
        until(h, "the look", |h| {
            let service = &h.state().service;
            service.state().catalog.is_some() && !service.state().looking
        });
    };
    calm(&mut h);
    soft(root.path(), "1.0.0", 2);
    service.check_now();
    until(&mut h, "Soft in the list", |h| {
        h.query_by_label("Install Soft").is_some()
    });
    click(&mut h, "Install Soft");
    until(&mut h, "Soft installed", |h| version(h).is_some());

    // While something plays it only waits.
    calm(&mut h);
    soft(root.path(), "1.1.0", 3);
    service.set(true, true);
    service.keep_up();
    until(&mut h, "the update", |h| {
        h.state()
            .service
            .state()
            .update("com.example.soft")
            .is_some()
    });
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(version(&h).unwrap(), "1.0.0");
    service.set(false, true);
    until(&mut h, "Soft updated", |h| version(h).unwrap() == "1.1.0");

    // The user goes back, and stays there.
    click(&mut h, "Installed");
    let back = "Go Back to 1.0.0 Soft";
    until(&mut h, "the way back", |h| h.query_by_label(back).is_some());
    click(&mut h, back);
    until(&mut h, "Soft as it was", |h| version(h).unwrap() == "1.0.0");
    calm(&mut h);
    service.keep_up();
    calm(&mut h);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(version(&h).unwrap(), "1.0.0");
    until(&mut h, "it is offered", |h| {
        h.query_by_label("Update Soft").is_some()
    });
    // (Once, not twice.)
    assert!(h.query_by_label_contains("1.1.0 Soft").is_none());
}

#[test]
fn a_repository_that_is_not_in_the_market_is_installed_from() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Halftone").is_some()
    });
    h.state_mut().panel.search = "https://github.com/someone/tidy".into();
    h.step();
    assert!(h.query_by_label("Halftone").is_none());
    let whose = "Published by someone. Nobody at BAE has looked at it.";
    assert!(h.query_by_label_contains(whose).is_some());
    assert!(
        h.query_by_label_contains("hang the graphics card")
            .is_some()
    );
    // One that is not there: what went wrong is said of that address, and of no other.
    h.state_mut().panel.search = "someone/tidy@9.9.9".into();
    h.step();
    click(&mut h, "Install someone/tidy@9.9.9");
    let gone = "GitHub has no someone/tidy@9.9.9";
    until(&mut h, "what went wrong", |h| {
        h.query_by_label_contains(gone).is_some()
    });
    assert!(h.query_by_label_contains(whose).is_some());
    h.state_mut().panel.search = "https://github.com/someone/tidy".into();
    h.step();
    assert!(h.query_by_label_contains(gone).is_none());
    click(&mut h, "Install someone/tidy");
    until(&mut h, "the question", |h| {
        h.query_by_label("Allow and Install").is_some()
    });
    assert!(h.query_by_label_contains("It is someone/tidy's").is_some());
    click(&mut h, "Allow and Install");
    until(&mut h, "Tidy installed", |h| {
        h.state().store().get("com.example.tidy").is_ok()
            && h.state().service.state().jobs.is_empty()
    });
    assert!(h.query_by_label("Install someone/tidy").is_none());
    // An address with a password in it is refused, and not shown again.
    h.state_mut().panel.search = "https://me:secret@github.com/someone/tidy".into();
    h.step();
    assert!(h.query_by_label_contains("a password in it").is_some());
}

#[test]
fn a_website_opens_without_an_install_button_or_a_release() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("market/entries");
    fs::create_dir_all(&folder).unwrap();
    let site = "https://example.org/tools";
    let entry = serde_json::json!({
        "id":"org.example.tools", "kind":"ae-plugin", "name":{"en":"Toolbox"},
        "summary":{"en":"Find effects"}, "author":{"name":"Example"}, "license":"LicenseRef-Proprietary",
        "category":"tool", "versions":[], "site":site, "sealed":true
    });
    fs::write(folder.join("org.example.tools.json"), entry.to_string()).unwrap();
    let mut h = open(root.path());
    h.state_mut().panel.search = "Toolbox".into();
    until(&mut h, "website card", |h| {
        h.query_by_label("Visit Website Toolbox").is_some()
    });
    assert!(h.query_by_label("Install Toolbox").is_none());
    click(&mut h, "Toolbox");
    assert!(h.query_by_label("Source Not Public").is_some());
    assert!(h.query_by_label("Install Toolbox").is_none());
    h.get_by_label("Visit Website Toolbox").click();
    let mut opened = Vec::new();
    for _ in 0..3 {
        h.step();
        for command in &h.output().platform_output.commands {
            if let egui::OutputCommand::OpenUrl(open) = command {
                opened.push(open.url.clone());
            }
        }
    }
    assert_eq!(opened, [site]);
    assert!(h.state().service.state().jobs.is_empty());
}

#[test]
fn a_plug_in_is_searched_for_and_looked_at() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Halftone").is_some()
    });
    h.state_mut().panel.search = "newspaper".into();
    h.step();
    assert!(h.query_by_label("Halftone").is_some() && h.query_by_label("Stagger Layers").is_none());
    click(&mut h, "Halftone");
    until(&mut h, "its page", |h| {
        h.query_by_label("Report a Problem").is_some()
    });
    assert!(h.query_by_label_contains("it carries no code").is_some());
    click(&mut h, "Back");
    assert!(h.query_by_label("Report a Problem").is_none());
    h.state_mut().panel.search = "no such thing".into();
    h.step();
    assert!(h.query_by_label("Halftone").is_none());
}

#[test]
fn repository_updates_need_a_click_and_ask_again_only_for_new_permissions() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    let service = h.state().service.clone();
    let id = "com.example.tidy";
    let market = root.path().join("market");
    let author = Store::new(&AppDirs::under_root(root.path().join("author")));
    let next = |version, extra| release(&author, root.path(), &market, version, extra);
    until(&mut h, "initial check", |_| !service.state().looking);
    h.state_mut().panel.search = "someone/tidy".into();
    h.step();
    click(&mut h, "Install someone/tidy");
    until(&mut h, "initial permissions", |_| {
        !service.state().asked.is_empty()
    });
    service.answer(true);
    until(&mut h, "installed", |_| service.state().jobs.is_empty());
    let installed = || service.state().installed(id).unwrap().record.clone();
    let one = installed();
    next("1.1.0", "");
    service.set(false, true);
    service.check_now();
    until(&mut h, "release", |_| !service.state().looking);
    assert_eq!(installed(), one);
    assert!(service.state().update(id).is_some());
    service.install(id);
    until(&mut h, "version two", |_| service.state().jobs.is_empty());
    let two = installed();
    assert_eq!(two.version.to_string(), "1.1.0");
    assert_ne!(one.approval, two.approval);
    next("1.2.0", "\n[permissions]\nproject = \"write\"\n");
    service.check_now();
    until(&mut h, "more access", |_| !service.state().looking);
    service.install(id);
    until(&mut h, "new permissions", |_| {
        !service.state().asked.is_empty()
    });
    service.answer(false);
    assert_eq!(installed(), two);
    service.go_back(id);
    until(&mut h, "old version", |_| {
        installed().version == one.version
    });
    assert_eq!(installed().approval, one.approval);
}

#[test]
fn discovered_products_are_virtualized_searchable_and_reversible() {
    use bae_platform::discovered::{Discoveries, NATIVE, Product};
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    let service = h.state().service.clone();
    until(&mut h, "market ready", |_| !service.state().looking);
    let list = Discoveries::new(&h.state().dirs);
    let rows = || {
        (0..1000)
            .map(|i| {
                let name = format!("Example {i}");
                Product {
                    kind: NATIVE,
                    id: format!("effect:{i}"),
                    name: name.clone(),
                    files: vec![PathBuf::from(format!("Plug-ins/Test/{i}.aex"))],
                    vendor: if i >= 990 { "Batch" } else { "Example" }.into(),
                    update: if i == 0 { "1.1.0" } else { "" }.into(),
                    effects: (0..3)
                        .map(|j| (format!("Test {i}.{j}"), format!("Item {i}.{j}")))
                        .collect(),
                    ..Default::default()
                }
            })
            .collect()
    };
    list.publish(&[NATIVE], rows());
    let products = list.clone();
    service.connect_ae(crate::Sources {
        list: list.clone(),
        turn: Default::default(),
        reason: str::to_owned,
        change: Box::new(move |request| match request {
            crate::Request::Remove(ids) => products.set_removed(&ids, true),
            crate::Request::Restore(ids) => {
                let restored = products.set_removed(&ids, false);
                products.publish(&[NATIVE], rows());
                restored
            }
            _ => false,
        }),
    });
    service.state().show_ae = true;
    let start = Instant::now();
    h.step();
    eprintln!(
        "Installed (1000 files / 3000 effects, including UI step): {:?}",
        start.elapsed()
    );
    // Only the first item has an Update button. The type column must not move.
    let mut types = h.output().shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == bae_ui::tr("AE Plug-in") => Some(t.pos.x),
        _ => None,
    });
    let x = types.next().expect("first product type");
    let next = types.next().expect("second product type");
    assert!(
        (x - next).abs() <= 1.,
        "type column moved from {x} to {next}"
    );
    assert!(h.query_by_label("Uninstall Example 0").is_some());
    assert!(h.query_by_label("Uninstall Example 990").is_none());
    assert!(h.query_by_label("Remove Selected").is_none());
    h.state_mut().panel.search = "Item 990.1".into();
    h.step();
    click(&mut h, "Uninstall Example 990");
    click(&mut h, "Cancel");
    assert_eq!(list.get().active.len(), 1000);
    click(&mut h, "Uninstall Example 990");
    click(&mut h, "Remove from BAE");
    until(&mut h, "removed", |_| list.get().removed.len() == 1);
    assert_eq!(list.get().active.len(), 999);
    click(&mut h, "Removed");
    click(&mut h, "Restore Example 990");
    until(&mut h, "restored", |_| list.get().active.len() == 1000);
    assert!(list.get().removed.is_empty());

    // Restore two in one action, then the remaining search results.
    let ids = (990..1000)
        .chain([800])
        .map(|i| format!("effect:{i}"))
        .collect();
    assert!(list.set_removed(&ids, true));
    h.state_mut().panel.search = "Batch".into();
    h.step();
    click(&mut h, "Select Example 990");
    click(&mut h, "Select Example 991");
    click(&mut h, "Restore Selected");
    until(&mut h, "restored selection", |_| {
        list.get().active.len() == 991
    });
    assert!(
        list.get()
            .removed
            .iter()
            .all(|p| !matches!(p.id.as_str(), "effect:990" | "effect:991"))
    );
    click(&mut h, "Restore All");
    until(&mut h, "restored matching rows", |_| {
        list.get().active.len() == 999
    });
    assert_eq!(list.get().removed[0].id, "effect:800");
}

#[cfg(target_os = "linux")]
#[test]
fn linux_panel_notice_on_the_card_and_details_leaves_other_installs_available() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("market/entries");
    fs::create_dir_all(&folder).unwrap();
    for (name, shelves) in [
        ("Markup", &["panel"][..]),
        ("Spline", &["tool"]),
        ("Square", &["composition-preset"]),
        ("Hybrid", &["panel", "tool"]),
    ] {
        let slug = name.to_ascii_lowercase();
        let entry = serde_json::json!({
            "id":format!("org.example.{slug}"), "kind":"script", "shelves":shelves,
            "name":{"en":name}, "summary":{"en":"Example"}, "author":{"name":"Example"},
            "license":"Apache-2.0", "category":"workflow",
            "versions":[{"version":"1.0.0", "published":"2026-12-28", "level":"script",
                "fingerprint":"f", "package":{"url":"example.baeplugin","size":1,"sha256":"00"}}]
        });
        fs::write(folder.join(format!("{slug}.json")), entry.to_string()).unwrap();
    }
    let mut h = open(root.path());
    h.state_mut().panel.search = "Markup".into();
    until(&mut h, "panel card", |h| {
        h.query_by_label("Markup").is_some()
    });
    let notice = "Extension panels are not yet supported on Linux.";
    assert!(h.query_by_label(notice).is_some());
    click(&mut h, "Markup");
    assert!(h.query_by_label("Report a Problem").is_some());
    assert!(h.query_by_label(notice).is_some());
    click(&mut h, "Back");
    for name in ["Spline", "Square", "Hybrid"] {
        h.state_mut().panel.search = name.into();
        h.step();
        assert!(h.query_by_label(&format!("Install {name}")).is_some());
        assert!(h.query_by_label(notice).is_none());
    }
}

/// Check the actual painted glyph rows as well as the accessible action bounds.
/// Harness adds an eight point outer margin on each side.
fn assert_market_layout(h: &Harness<'_, App>, width: f32) {
    let mut labels = Vec::new();
    let mut card = None;
    for shape in &h.output().shapes {
        if let egui::Shape::Rect(r) = &shape.shape
            && matches!(h.state().panel.page, crate::panel::Page::Found(_))
            && [bae_ui::theme::color::TIMELINE_BG, bae_ui::theme::color::ROW].contains(&r.fill)
            && r.rect.height() > 120.
        {
            card = Some(r.rect);
        }
        let egui::Shape::Text(t) = &shape.shape else {
            continue;
        };
        let rect = t.galley.rect.translate(t.pos.to_vec2());
        if !shape.clip_rect.intersects(rect) || !rect.is_positive() {
            continue;
        }
        let text = t.galley.text();
        assert!(
            rect.left() >= 7. && rect.right() <= width + 9.,
            "{width}: {text:?} {rect:?}"
        );
        if let Some(card) = card {
            assert!(
                card.expand(0.5).contains_rect(rect),
                "{width}: {text:?} {rect:?} outside {card:?}"
            );
        }
        for (r, other) in &labels {
            assert!(
                !rect.shrink(0.5).intersects(*r),
                "{width}: {other:?} {r:?} overlaps {text:?} {rect:?}"
            );
        }
        labels.push((rect, text));
    }
    let search = h.get_by_label(bae_ui::tr("Search")).rect();
    let file = h.get_by_label(bae_ui::tr("Install from File...")).rect();
    assert!(!search.intersects(file), "{width}: {search:?} {file:?}");
    assert_eq!(search.bottom() < file.top(), width < 420.);
    let filter = h.query_by_label(bae_ui::tr("Kinds"));
    assert_eq!(filter.is_some(), width < 560.);
    if let Some(menu) = filter {
        assert!(menu.rect().right() <= search.left() - 27.);
        assert!(!menu.rect().intersects(file));
    }
}

#[test]
fn settings_gear_in_a_narrow_market_edits_only_the_installed_package() {
    use bae_plugin::settings::Local;
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "catalog", |h| {
        h.query_by_label("Install Halftone").is_some()
    });
    click(&mut h, "Install Halftone");
    until(&mut h, "installed", |h| {
        h.state().store().get("org.bae.halftone").is_ok()
    });
    let package = root.path().join("night");
    fs::create_dir(&package).unwrap();
    fs::write(package.join("night.toml"), "[colors]\npanel = '#141d2e'\n").unwrap();
    fs::write(
        package.join("bae-plugin.toml"),
        r#"
schema_version = 1
[plugin]
id = "org.test.night"
name = "Night"
version = "1.0.0"
api = "1.3"
host = ">=0.2.19"
[[skin]]
id = "night"
name = "Night"
file = "night.toml"
[[setting]]
key = "round"
name = {en="Round", zh="取整"}
type = "toggle"
default = true
"#,
    )
    .unwrap();
    let store = h.state().store();
    let staged = store.stage(&package).unwrap();
    let ask = staged.ask();
    store
        .install(
            staged,
            bae_market::Origin::File,
            ask.as_ref().map(|a| a.approval.as_str()),
        )
        .unwrap();
    let local = Local::open(&h.state().dirs.config, "org.test.night");
    let service = h.state().service.clone();
    service.read_again();
    h.state_mut().panel.page =
        crate::panel::Page::Installed(crate::mine::Mine::On(crate::shelves::On::All));
    h.set_size(egui::vec2(336., 736.));
    let gear = "Plug-in Settings Night";
    until(&mut h, "gear", |h| h.query_by_label(gear).is_some());
    assert!(h.query_by_label("Plug-in Settings Halftone").is_none());
    for scale in [1., 1.5] {
        h.set_pixels_per_point(scale);
        h.run_steps(16);
        let gear_rect = h.get_by_label(gear).rect();
        let enabled = h.get_by_label("Enabled Night").rect();
        assert!(!gear_rect.intersects(enabled));
        assert!((gear_rect.center().y - enabled.center().y).abs() <= 1.);
        click(&mut h, gear);
        until(&mut h, "controls", |h| {
            h.query_by_label("Restore Defaults").is_some()
        });
        h.query_all_by_label("Round")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox)
            .unwrap()
            .click();
        h.run_steps(2);
        assert_eq!(local.get("round"), false);
        click(&mut h, "Restore Defaults");
        assert!(local.get("round").is_null());
        click(&mut h, "Back");
        assert!(h.query_by_label(gear).is_some());
    }
}

#[test]
fn narrow_market_keeps_search_and_actions_separate() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Install Halftone").is_some()
    });
    for scale in [1., 1.5] {
        h.set_pixels_per_point(scale);
        h.step();
        for width in [320., 419., 420., 559., 560., 900.] {
            h.set_size(egui::vec2(width + 16., 736.));
            h.run_steps(16);
            assert_market_layout(&h, width);
            let card = h.get_by_label("Halftone").rect();
            let button = h.get_by_label("Install Halftone").rect();
            assert!(card.contains_rect(button));
            let title = h
                .output()
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Halftone" => {
                        Some(t.galley.rect.translate(t.pos.to_vec2()))
                    }
                    _ => None,
                })
                .unwrap();
            assert!(card.contains_rect(title));
            assert!(!title.intersects(button));
            assert_eq!(title.bottom() <= button.top(), width < 420.);
            h.state_mut().panel.open("org.bae.halftone");
            h.step();
            assert_market_layout(&h, width);
            h.state_mut().panel.page = crate::panel::Page::Found(crate::shelves::On::All);
        }
    }
}

#[test]
fn compact_menu_filters_installed_and_opens_the_guide() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Install Halftone").is_some()
    });
    click(&mut h, "Install Halftone");
    until(&mut h, "installed", |h| {
        h.state()
            .service
            .state()
            .installed("org.bae.halftone")
            .is_some()
    });
    h.set_size(egui::vec2(336., 536.));
    h.run_steps(16);
    click(&mut h, "Kinds");
    click(&mut h, "Installed  (1)");
    assert_market_layout(&h, 320.);
    click(&mut h, "Uninstall... Halftone");
    assert_market_layout(&h, 320.);
    click(&mut h, "Keep");
    click(&mut h, "Kinds");
    click(&mut h, "All Plug-ins  (2)");
    assert!(h.query_by_label("Halftone").is_some());
    click(&mut h, "Kinds");
    click(&mut h, "Effects  (1)");
    assert!(h.query_by_label("Halftone").is_some());
    assert!(h.query_by_label("Stagger Layers").is_none());
    click(&mut h, "Kinds");
    h.get_by_label("Submit a Plug-in").click();
    h.step();
    let guide = bae_platform::links::plug_in_guide("en");
    assert!(h.output().platform_output.commands.iter().any(|command| {
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.url == guide)
    }));
}

#[test]
fn resizing_keeps_search_focus_and_elides_long_authors() {
    let root = tempfile::tempdir().unwrap();
    let mut h = open(root.path());
    until(&mut h, "the catalog", |h| {
        h.query_by_label("Install Halftone").is_some()
    });
    let author = "Long Author Name ".repeat(7);
    {
        let mut state = h.state().service.state();
        let catalog = Arc::make_mut(state.catalog.as_mut().unwrap());
        for listing in &mut catalog.plugins {
            listing.author.name.clone_from(&author);
        }
    }
    h.get_by_label("Search").click();
    h.step();
    for width in [560., 559., 420., 419., 320., 900., 320.] {
        h.set_size(egui::vec2(width + 16., 736.));
        for _ in 0..5 {
            h.step();
            let search = h.get_by_label("Search").rect().expand2(egui::vec2(4., 0.));
            assert!(!search.intersects(h.get_by_label("Install from File...").rect()));
        }
    }
    h.event(egui::Event::Text("Half".into()));
    h.step();
    assert_eq!(h.state().panel.search, "Half");
    let by = h
        .output()
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(&author) && t.galley.elided => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .expect("long author should end in an ellipsis");
    assert!(h.get_by_label("Halftone").rect().contains_rect(by));
    h.hover_at(by.center());
    h.run_steps(45);
    assert!(h.output().shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text().starts_with(&author) && !t.galley.elided)
    }));
}
