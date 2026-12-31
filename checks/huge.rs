use super::*;
use bae_model::{FrameRate, PrimPath, Time, Value};
use bae_ui::WorkbenchContext;
use bae_ui_motion::SharedSession;
use egui::{Event, PointerButton};
use std::time::Duration;

fn file_num(pid: u32, key: &str) -> usize {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with(key))
        .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or_default()
}
fn calls() -> usize {
    fs::read_to_string(std::env::var_os("BAE_TAKES_MEMORY_LOG").unwrap())
        .unwrap_or_default()
        .lines()
        .count()
}
type Watch = Vec<Box<dyn Fn() -> usize>>;
fn mark(doc: &Document, w: &Watch, label: &str) {
    println!("BUDGET {label} gpu={} preview={}",bae_media::memory::rendered().bytes(),bae_media::memory::preview_ram().bytes());
    let pid = std::process::id();
    let mut pids = bae_aex::effect::processes();
    pids.extend(bae_aex::stay::processes().into_iter().map(|(p, _)| p));
    pids.sort_unstable();
    pids.dedup();
    let child = pids.iter().map(|p| file_num(*p, "VmRSS:")).sum::<usize>();
    let mi = unsafe { libc::mallinfo2() };
    println!(
        "MARK {label} rss={} hwm={} malloc={} free={} nodes={} old_comps={:?} undo={} pids={pids:?} child={} draws={} threads={}",
        file_num(pid, "VmRSS:"),
        file_num(pid, "VmHWM:"),
        (mi.uordblks + mi.hblkhd) / 1024,
        mi.fordblks / 1024,
        w.iter().map(|v| v()).sum::<usize>(),
        bae_anim::watch3751(),
        doc.undo_state().0.is_some(),
        child,
        calls(),
        file_num(pid, "Threads:")
    );
}
fn generate(path: &Path, param: &str) {
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let comp = scene
        .comp("Heavy", 960, 540, FrameRate::FPS_24, Time::from_seconds(8.))
        .unwrap();
    let a = scene
        .solid_asset("tile", [0.2, 0.3, 0.4, 1.], 32, 32)
        .unwrap();
    for j in 0..300 {
        let l = scene
            .layer(&comp, &format!("L{j}"), "solid", Some(&a))
            .unwrap();
        for t in 0..24 {
            scene
                .key(
                    &l,
                    "transform:position",
                    Time::from_seconds(t as f64 / 12.),
                    Value::Vec3([
                        (j % 20 * 48 + 24) as f64 + (t % 4) as f64,
                        (j / 20 * 36 + 18) as f64,
                        0.,
                    ]),
                )
                .unwrap();
        }
        scene
            .expression(&l, "transform:rotation", "time * 20")
            .unwrap();
        scene.prim(&format!("{l}/effects"), "Folder").unwrap();
        for k in 0..2 {
            let f = scene.prim(&format!("{l}/effects/fx{k}"), "Effect").unwrap();
            scene
                .set(
                    &f,
                    "match_name",
                    Value::String("BAE Takes Memory".to_owned()),
                )
                .unwrap();
            scene.set(&f, "enabled", Value::Bool(true)).unwrap();
            scene.set(&f, param, Value::Int(0)).unwrap();
        }
    }
    Project::from_stage(scene.into_stage())
        .save_as(path)
        .unwrap();
    println!("FILE {}", path.metadata().unwrap().len());
}
struct Test {
    app: bae_app::App,
    ws: crate::ui::Workspace,
    doc: Document,
    ctx: egui::Context,
    session: SharedSession,
    reg: Arc<bae_gpu::viewport::ViewportTextureRegistry>,
    generation: u64,
    watch: Watch,
}
impl Test {
    fn small(&mut self) {
        let d = &mut self.doc;
        let c = d
            .commands
            .execute(
                &mut d.project.stage,
                &d.author,
                "comp.create",
                serde_json::json!({"width":960,"height":540,"fps":24,"duration":225792000}),
            )
            .unwrap()
            .output["path"]
            .clone();
        let l = d
            .commands
            .execute(
                &mut d.project.stage,
                &d.author,
                "layer.create",
                serde_json::json!({"comp":c,"kind":"solid"}),
            )
            .unwrap()
            .output["path"]
            .clone();
        self.select(c.as_str().unwrap(), l.as_str().unwrap());
    }
    fn select(&self, comp: &str, layer: &str) {
        let mut s = self.session.lock();
        let c = PrimPath::new(comp).unwrap();
        s.open_comp(&c);
        s.selected_items = vec![c];
        s.selected_layers = vec![PrimPath::new(layer).unwrap()];
    }
    fn frame(&mut self, events: Vec<Event>) -> [u64; 4] {
        let Self {
            ref mut app,
            ref mut ws,
            ref doc,
            ref ctx,
            ref session,
            ref reg,
            ref mut generation,
            ..
        } = *self;
        let wb = ws.workbench();
        let menus = app.registry::<bae_ui::MenuItemSpec>();
        let start = Instant::now();
        let stage = doc.stage();
        std::hint::black_box(doc.state());
        std::hint::black_box(doc.undo_state());
        session.keep_sound();
        {
            let mut s = session.lock();
            s.sync_playback(stage);
            s.tick(Instant::now());
        }
        let cx = WorkbenchContext {
            stage,
            author: &doc.author,
            resources: app.resources(),
            title: "Local",
            dirty: doc.is_dirty(),
        };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1920., 1080.),
            )),
            events,
            ..Default::default()
        };
        let before = Instant::now();
        let out = ctx.run_ui(raw, |ui| {
            let _ = wb.ui(ui, &cx, |_| {});
        });
        let end = Instant::now();
        *generation += 1;
        let menu = bae_ui::menu::MenuContext::new(stage, app.resources(), wb.active_workspace())
            .with_focused(wb.focused_panel().map(|p| p.as_str()))
            .with_generation(*generation);
        for entry in menus.snapshot().iter() {
            let spec = entry.item();
            std::hint::black_box((
                spec.is_enabled(&menu),
                spec.is_checked(&menu),
                spec.label(&menu),
            ));
        }
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        std::hint::black_box(meshes.len());
        drop(meshes);
        drop(out.textures_delta);
        for e in reg.snapshot() {
            if e.texture.is_some() && e.display_handle.is_none() {
                reg.set_display_handle(e.id, Some(e.id.raw()));
            }
        }
        session.lock().frame_presented(Instant::now());
        let done = Instant::now();
        [done - start, before - start, end - before, done - end].map(|v| v.as_micros() as u64)
    }
    fn snap(&mut self, label: &str) {
        mark(&self.doc, &self.watch, label);
        bae_ui_motion::WATCH3751.store(true, std::sync::atomic::Ordering::Relaxed);
        self.frame(vec![]);
    }
    fn frames(&mut self, label: &str, n: usize) {
        let mut rows = Vec::new();
        let start = Instant::now();
        let begin = calls();
        for _ in 0..n {
            let now = Instant::now();
            rows.push(self.frame(vec![]));
            std::thread::sleep(Duration::from_micros(16667).saturating_sub(now.elapsed()));
        }
        let first = rows[0];
        rows.sort_unstable();
        let sum = rows.iter().map(|v| v[0]).sum::<u64>();
        let s = self.session.lock();
        println!(
            "FRAME {label} n={n} first={first:?} median={:?} p95={:?} max={:?} mean={} wall={} draws={} playing={} pics={:?} time={:?}",
            rows[n / 2],
            rows[n * 95 / 100],
            rows[n - 1],
            sum / n as u64,
            start.elapsed().as_millis(),
            calls() - begin,
            s.is_playing(),
            s.preview_pictures(),
            s.active_time()
        );
        drop(s);
        self.snap(label);
    }
    fn tabs(&mut self, label: &str) {
        for target in ["effect_controls", "project"] {
            let wb = self.ws.workbench();
            let id = wb.dock().frame_of(&"project".into()).unwrap();
            let tabs = wb.dock().tab_rects(&self.ctx, id);
            let slot = wb
                .dock()
                .frame(id)
                .unwrap()
                .tabs
                .iter()
                .position(|p| p.as_str() == target)
                .unwrap();
            let pos = tabs.iter().find(|(i, _)| *i == slot).unwrap().1.center();
            let click = |pressed| {
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]
            };
            let data = [
                vec![Event::PointerMoved(pos)],
                click(true),
                click(false),
                vec![],
                vec![],
            ]
            .map(|events| self.frame(events));
            println!("TAB {label} {target} {data:?}");
            self.frames(&format!("{label}_{target}"), 16);
        }
    }
    fn play(&mut self) {
        let c = self.session.lock().active_comp.clone().unwrap();
        let info = bae_motion::query::comp_info(self.doc.stage(), &c).unwrap();
        self.session.lock().play(&info);
    }
    fn close(&mut self, label: &str) {
        let t = Instant::now();
        crate::view_state::remember(&self.app, &mut self.doc);
        self.ws.remember_project_workspace(&mut self.doc);
        self.doc.new_project();
        crate::view_state::project_opened(&mut self.app, &self.doc, &mut self.ws);
        println!("ACTION {label} us={}", t.elapsed().as_micros());
        mark(&self.doc, &self.watch, label);
    }
}
pub fn probe() {
    let case = std::env::var("CASE").unwrap();
    let path = PathBuf::from(std::env::var_os("FIXTURE").unwrap());
    let folder = PathBuf::from(std::env::var_os("BAE_HOME").unwrap());
    bae_platform::record_launches();
    let mut modules = bae_app::AppBuilder::new();
    modules
        .add_module(bae_effects::EffectsModule)
        .add_module(bae_ui::UiModule)
        .add_module(bae_ui_motion::MotionUiModule);
    let exe = PathBuf::from(std::env::var_os("RUNNER3653").unwrap());
    let dst = folder.join("TakesMemory.plugin/Contents/MacOS/TakesMemory");
    fs::create_dir_all(dst.parent().unwrap()).unwrap();
    fs::copy(exe.with_file_name("examples/libtakes_memory.so"), dst).unwrap();
    let registries = bae_plugin::AppEffectRegistries {
        definitions: modules.registry(),
        effects: modules.registry(),
    };
    let result = bae_aex::catalog::register_installed(
        &registries,
        &bae_plugin::Notices::default(),
        &exe,
        &bae_aex::catalog::CacheFile::new(folder.join("cache.json")),
        &[folder.clone()],
        bae_app::PendingRegistrations::start().1,
        false,
    );
    assert_eq!(result.effects, 1, "{:?}", result.problems);
    let param = bae_model::effect::param_attr(
        registries
            .definitions
            .get(&bae_render::effect::registry_id("BAE Takes Memory"))
            .unwrap()
            .params[0]
            .id,
    );
    if case == "generate" {
        generate(&path, &param);
        return;
    }
    let mut app = modules.build();
    let reg = Arc::new(bae_gpu::viewport::ViewportTextureRegistry::new());
    app.insert_resource(bae_gpu::testing::shared_context().unwrap());
    app.insert_resource(reg.clone());
    let mut doc = Document::new(None);
    doc.author = AuthorId::new("user:artist1").unwrap();
    bae_motion::register_commands(&mut doc.commands);
    bae_motion::effect::register_effect_commands(&mut doc.commands, registries.definitions.clone());
    let ws = crate::ui::Workspace::new(&mut app, Default::default());
    let ctx = bae_ui::testing::ctx_with_fonts();
    let session = app.resource::<SharedSession>().unwrap().clone();
    let mut x = Test {
        app,
        ws,
        doc,
        ctx,
        session,
        reg,
        generation: 0,
        watch: vec![],
    };
    x.frames("empty", 12);
    let start=Instant::now();
    *bae_ui_motion::FIRST3751.lock().unwrap()=Some(start);
    x.small();
    x.frames("baseline_warm", 50);
    x.tabs("baseline");
    x.play();
    x.frames("baseline_play", 120);
    x.session.lock().stop();
    x.frames("baseline_idle", 60);
    let start = Instant::now();
    let (opened, ae) = crate::files::read_project(&path, &|_| None).unwrap();
    assert!(ae.is_none());
    crate::view_state::open_read_project(&mut x.app, &mut x.doc, &mut x.ws, &path, opened, None);
    println!("ACTION open us={}", start.elapsed().as_micros());
    x.select("/comps/Heavy", "/comps/Heavy/layers/L0");
    x.doc.commands.execute(&mut x.doc.project.stage,&x.doc.author,"attr.set",serde_json::json!({"path":"/comps/Heavy/layers/L0/effects/fx0","attr":"enabled","value":Value::Bool(false)})).unwrap();
    x.doc.commands.execute(&mut x.doc.project.stage,&x.doc.author,"attr.set",serde_json::json!({"path":"/comps/Heavy/layers/L0/effects/fx0","attr":"enabled","value":Value::Bool(true)})).unwrap();
    x.watch = x.doc.stage().sublayers().map(|l| l.watch3751()).collect();
    mark(&x.doc, &x.watch, "opened");
    x.frames("large_warm", 100);
    x.play();
    x.frames("large_play", 240);
    x.tabs("large");
    if case == "stopped" {
        x.session.lock().stop();
        x.frames("large_idle", 90);
    }
    x.close("close");
    x.frames("closed", 60);
    x.close("new");
    let start = Instant::now();
    *bae_ui_motion::FIRST3751.lock().unwrap()=Some(start);
    x.small();
    println!("ACTION add_small us={}", start.elapsed().as_micros());
    x.frames("small_warm", 50);
    x.tabs("small");
    x.play();
    x.frames("small_play", 120);
    x.session.lock().stop();
    x.frames("small_idle", 60);
    x.frames("small_later", 300);
    bae_ui_motion::probe_purge3751(&x.session);
    x.frames("purge", 60);
    x.tabs("purge");
    unsafe {
        libc::malloc_trim(0);
    }
    x.frames("trim", 60);
    x.play();
    x.frames("before_exit",24);
    EXIT_TEST
    let Test {
        app,
        ws,
        doc,
        ctx,
        session,
        reg,
        watch,
        ..
    } = x;
    drop(ws);
    drop(ctx);
    drop(reg);
    std::thread::sleep(Duration::from_secs(1));
    mark(&doc, &watch, "drop_ui");
    drop(session);
    drop(app);
    drop(registries);
    std::thread::sleep(Duration::from_secs(1));
    unsafe {
        libc::malloc_trim(0);
    }
    mark(&doc, &watch, "drop_app");
    assert!(calls() > 0, "sample effects did not run");
}
