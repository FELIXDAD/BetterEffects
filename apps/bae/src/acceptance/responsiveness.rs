//! UI responsiveness on a heavy project: how long the UI thread takes per
//! frame (input, layout, painting the panels, dispatching what they asked
//! for) while scrubbing, scrolling the timeline, clicking layers, opening
//! context menus and dragging a layer in the viewer. A benchmark, run in an
//! optimized build:
//!
//! `cargo test --release -p bae-shell --lib ui_frame_times_on_a_600_layer_project -- --ignored --nocapture`
//!
//! `ui_frame_times_on_a_heavy_project` has 200 layers,
//! `ui_frame_times_on_a_1000_layer_project` 1000. The 600-layer test also measures
//! tessellation, color mapping and common panels. BAE_SMOKE_SKIN selects a preset.
//! `BAE_HEAVY_VIDEO=<file.mp4>` makes a fifth of the layers video layers.

use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use egui_kittest::kittest::Queryable as _;
use serde_json::json;

use super::*;

/// A comp with `count` layers: video (or solids), text with expressions,
/// shapes with expressions and keyframes, solids with effects, adjustment
/// layers and nulls parenting others.
pub(super) fn heavy_project(h: &mut Ui, count: usize) {
    new_comp(h);
    let comp = h.state().active_comp().expect("comp");
    let video = std::env::var_os("BAE_HEAVY_VIDEO").map(std::path::PathBuf::from);
    let asset = video.as_ref().map(|path| {
        let source = bae_media::MediaFormats::builtin()
            .find(path)
            .and_then(|f| f.open(path))
            .expect("open BAE_HEAVY_VIDEO");
        let attrs: serde_json::Map<String, serde_json::Value> = source
            .info()
            .asset_attributes()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), serde_json::to_value(v).unwrap()))
            .collect();
        h.state_mut().invoke(Invocation::with_params(
            "item.import",
            json!({"files": [{"path": path.to_string_lossy(), "attrs": attrs}]}),
        ));
        settle(h);
        let assets = PrimPath::new(bae_motion::query::ASSETS_FOLDER).unwrap();
        h.state().stage().children(&assets)[0].clone()
    });
    let create = |h: &mut Ui, params: serde_json::Value| {
        let mut params = params;
        params["comp"] = json!(comp);
        h.state_mut()
            .invoke(Invocation::with_params("layer.create", params));
    };
    for i in 0..count {
        let (x, y) = (
            100.0 + (i * 137 % 1720) as f64,
            80.0 + (i * 71 % 920) as f64,
        );
        match i % 5 {
            0 if asset.is_some() => create(
                h,
                json!({"kind": "footage", "source": asset, "name": format!("Video {i}")}),
            ),
            0 | 3 => create(
                h,
                json!({"kind": "solid", "name": format!("Solid {i}"), "size": [320, 180],
                       "color": [0.2, 0.4 + (i % 7) as f64 * 0.05, 0.8, 1.0]}),
            ),
            1 => create(
                h,
                json!({"kind": "text", "name": format!("Title {i}"),
                       "text": format!("Heavy project line {i}"), "font_size": 48.0,
                       "position": [x, y]}),
            ),
            2 => create(
                h,
                json!({"kind": "shape", "name": format!("Shape {i}"),
                       "shape": (["rect", "ellipse", "star"][i % 3]),
                       "color": [1.0, 0.6, 0.2, 1.0], "position": [x, y]}),
            ),
            _ => create(
                h,
                json!({"kind": if i % 2 == 0 { "adjustment" } else { "null" },
                       "name": format!("Control {i}")}),
            ),
        }
    }
    settle(h);
    let layers = h.state().layers();
    assert!(layers.len() >= count, "{} layers", layers.len());
    let names: Vec<(PrimPath, String)> = layers
        .iter()
        .map(|l| (l.clone(), h.state().name(l)))
        .collect();
    let named = |prefix: &str| -> Vec<PrimPath> {
        names
            .iter()
            .filter(|(_, n)| n.starts_with(prefix))
            .map(|(l, _)| l.clone())
            .collect()
    };
    let solids = named("Solid ");
    for effect in ["ADBE Gaussian Blur 2", "ADBE Drop Shadow", "ADBE Glo2"] {
        h.state_mut().invoke(Invocation::with_params(
            "effect.apply",
            json!({"layers": solids, "match_name": effect}),
        ));
    }
    let sec = bae_model::Time::FLICKS_PER_SECOND;
    for layer in named("Title ") {
        h.state_mut().invoke(Invocation::with_params(
            "attr.set_expression",
            json!({"path": layer, "attr": "transform:position", "source": "wiggle(2, 40)"}),
        ));
    }
    for layer in named("Shape ") {
        h.state_mut().invoke(Invocation::with_params(
            "attr.set_expression",
            json!({"path": layer, "attr": "transform:rotation", "source": "time * 45 + index"}),
        ));
        h.state_mut().invoke(Invocation::with_params(
            "attr.set_animated",
            json!({"path": layer, "attr": "transform:scale", "animated": true, "time": 0}),
        ));
        h.state_mut().invoke(Invocation::with_params(
            "attr.set_at",
            json!({"path": layer, "attr": "transform:scale", "time": 3 * sec,
                   "value": {"type": "vec3", "value": [160.0, 160.0, 100.0]}}),
        ));
    }
    settle(h);
    let failed: Vec<_> = h
        .state()
        .outcomes
        .iter()
        .filter(|(_, o)| o.starts_with("failed"))
        .collect();
    assert!(failed.is_empty(), "{failed:?}");
}

/// Wall time per UI frame. On macOS also report CPU time. Windows thread
/// accounting is too coarse for individual frames.
struct Times {
    name: &'static str,
    finish_paint: bool,
    frames: Vec<Duration>,
    #[cfg(target_os = "macos")]
    cpu: Vec<Duration>,
}

/// CPU time this thread has used.
#[cfg(target_os = "macos")]
fn thread_cpu() -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` is a valid out-pointer for the call.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

impl Times {
    fn new(name: &'static str, finish_paint: bool) -> Self {
        Times {
            name,
            finish_paint,
            frames: Vec::new(),
            #[cfg(target_os = "macos")]
            cpu: Vec::new(),
        }
    }

    /// One frame with `events` as its input.
    fn frame(&mut self, h: &mut Ui, events: impl IntoIterator<Item = Event>) {
        h.input_mut().events.extend(events);
        let t = Instant::now();
        #[cfg(target_os = "macos")]
        let c = thread_cpu();
        frame(h);
        if self.finish_paint {
            // The harness retains its shapes for hit testing after the frame.
            let output = h.output();
            let mut meshes = h
                .ctx
                .tessellate(output.shapes.clone(), output.pixels_per_point);
            bae_ui::theme::apply_appearance(&mut meshes);
            std::hint::black_box(meshes);
        }
        self.frames.push(t.elapsed());
        #[cfg(target_os = "macos")]
        self.cpu.push(thread_cpu() - c);
    }

    fn report(&self) -> String {
        let sorted = |d: &[Duration]| {
            let mut ms: Vec<f64> = d.iter().map(|d| d.as_secs_f64() * 1e3).collect();
            ms.sort_by(f64::total_cmp);
            ms
        };
        if self.finish_paint {
            let ns: Vec<_> = self.frames.iter().map(Duration::as_nanos).collect();
            println!("skin_frame_ns {} {ns:?}", self.name);
        }
        let ms = sorted(&self.frames);
        let at = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        let wall = format!(
            "{:<10} {:>4} frames  p50 {:>7.2} ms  p99 {:>7.2} ms  max {:>7.2} ms",
            self.name,
            ms.len(),
            at(&ms, 0.5),
            at(&ms, 0.99),
            ms[ms.len() - 1],
        );
        #[cfg(target_os = "macos")]
        let wall = {
            let cpu = sorted(&self.cpu);
            format!(
                "{wall}  | CPU p50 {:>6.2}  p99 {:>6.2}  max {:>6.2}",
                at(&cpu, 0.5),
                at(&cpu, 0.99),
                cpu[cpu.len() - 1]
            )
        };
        wall
    }
}

fn button(pos: Pos2, pressed: bool, button: PointerButton) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Timeline rows of the layers painted in the last frame (name cells).
fn rows(h: &Ui) -> Vec<Rect> {
    let head = timeline_header(h).expect("timeline");
    find_texts(h, |t| {
        ["Video ", "Solid ", "Title ", "Shape ", "Control "]
            .iter()
            .any(|p| t.starts_with(p))
    })
    .into_iter()
    .filter(|r| r.top() > head.bottom() && r.left() < head.left() + 400.0)
    .collect()
}

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn ui_frame_times_on_a_heavy_project() {
    ui_frame_times(200);
}

/// What an agent's sublayer over the user's costs. Of two projects that look the
/// same the user changed three properties of every layer in one, and an agent in
/// the other. They take turns frame by frame, so that whatever else the computer
/// does meets both alike. `BAE_HEAVY_SAVE`: a folder both are saved in, to play
/// them ([`super::project_playback`]).
#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn ui_frame_times_with_an_agents_sublayer() {
    let both = [By::User, By::Agent].into_iter().filter_map(|by| {
        let mut app = Gui::new();
        app.with_gpu().then(|| {
            app.app.insert_resource(std::sync::Arc::new(
                bae_gpu::viewport::ViewportTextureRegistry::new(),
            ));
            let mut h = gui_with(app);
            heavy_project(&mut h, 200);
            change_every_layer(&mut h, by);
            if let Some(folder) = std::env::var_os("BAE_HEAVY_SAVE") {
                let path = std::path::Path::new(&folder).join(format!("{by:?}.bae"));
                h.state_mut().doc.save_as(&path).unwrap();
            }
            pause(&mut h);
            h
        })
    });
    let mut both: Vec<Ui> = both.collect();
    if both.len() < 2 {
        return;
    }
    println!("UI frame times, 200 layers changed by the user, and by an agent:");
    turns(&mut both, "idle", 1500, |_| Box::new(|_| Vec::new()));

    turns(&mut both, "scrub", 600, |h| {
        let head = timeline_header(h).expect("timeline");
        let tick = find_texts(h, |t| t == "02s" || t == "02:00f")
            .into_iter()
            .find(|r| r.left() > head.right())
            .expect("a ruler label");
        let at = move |i: usize| tick.center() + egui::vec2(-120.0 + (i % 60) as f32 * 8.0, 0.0);
        Box::new(move |i| match i {
            0 => vec![Event::PointerMoved(at(0))],
            1 => vec![button(at(0), true, PointerButton::Primary)],
            599 => vec![button(at(0), false, PointerButton::Primary)],
            _ => vec![Event::PointerMoved(at(i))],
        })
    });

    turns(&mut both, "scroll", 480, |h| {
        let first = rows(h).first().copied().expect("layer rows");
        let over = first.center() + egui::vec2(100.0, 40.0);
        Box::new(move |i| {
            let down = i % 120 < 60;
            vec![
                Event::PointerMoved(over),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, if down { -60.0 } else { 60.0 }),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                },
            ]
        })
    });

    turns(&mut both, "click", 480, |h| {
        let rows = rows(h);
        Box::new(move |i| {
            let at = rows[i / 6 % rows.len()].center();
            match i % 6 {
                0 => vec![Event::PointerMoved(at)],
                1 => vec![button(at, true, PointerButton::Primary)],
                2 => vec![button(at, false, PointerButton::Primary)],
                _ => Vec::new(),
            }
        })
    });

    for h in &mut both {
        let some: Vec<PrimPath> = h.state().layers().into_iter().take(5).collect();
        h.state().session().lock().selected_layers = some;
        settle(h);
    }
    // One edit in five frames, then those undone and done again.
    let keys = |modifiers: Modifiers, key: Key, i: usize| {
        let events = key_events(modifiers, key).into_iter();
        events.skip(i % 5).take(1).collect::<Vec<_>>()
    };
    turns(&mut both, "nudge", 400, |_| {
        Box::new(move |i| keys(Modifiers::NONE, Key::ArrowRight, i))
    });
    turns(&mut both, "undo/redo", 400, |_| {
        Box::new(move |i| {
            let again = i / 100 % 2 == 1;
            let shift = if again {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            keys(Modifiers::COMMAND | shift, Key::Z, i)
        })
    });

    for h in &mut both {
        let first = h.state().layers()[0].clone();
        h.state().session().lock().selected_layers = vec![first];
        settle(h);
        key(h, Modifiers::NONE, Key::T);
    }
    turns(&mut both, "value drag", 480, |h| {
        let label = find_texts(h, |t| t == "Opacity").into_iter().next();
        let label = label.expect("Opacity row");
        let value = find_texts(h, |t| t.ends_with('%'))
            .into_iter()
            .filter(|r| (r.center().y - label.center().y).abs() < 4.0 && r.left() > label.right())
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .expect("Opacity value");
        let from = value.center();
        Box::new(move |i| match i {
            0 => vec![Event::PointerMoved(from)],
            1 => vec![button(from, true, PointerButton::Primary)],
            479 => vec![button(from, false, PointerButton::Primary)],
            _ => vec![Event::PointerMoved(
                from - egui::vec2((i % 45) as f32 * 2.0, 0.0),
            )],
        })
    });
}

/// What to do in each frame.
type Input = Box<dyn Fn(usize) -> Vec<Event>>;

/// Both projects get the same input, by turns.
fn turns(both: &mut [Ui], name: &'static str, frames: usize, input: impl Fn(&Ui) -> Input) {
    both.iter_mut().for_each(settle);
    let input = [input(&both[0]), input(&both[1])];
    let mut times = [Times::new(name, false), Times::new(name, false)];
    for i in 0..frames {
        for k in [i % 2, 1 - i % 2] {
            times[k].frame(&mut both[k], input[k](i));
        }
    }
    println!(
        "  user   {}\n  agent  {}",
        times[0].report(),
        times[1].report()
    );
}

/// [`ui_frame_times_on_a_heavy_project`] with 1000 layers.
#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn ui_frame_times_on_a_1000_layer_project() {
    ui_frame_times(1000);
}

#[test]
#[ignore = "skin benchmark: run in release with --ignored --nocapture"]
fn ui_frame_times_on_a_600_layer_project() {
    ui_frame_times(600);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    User,
    Agent,
}

/// Changes three properties of every layer.
fn change_every_layer(h: &mut Ui, by: By) {
    use bae_agent::{AgentIdentity, AgentSession, Permission, Selection, Step};
    let layers = h.state().layers();
    let values = [
        (
            "transform:opacity",
            serde_json::json!({"type": "float", "value": 90.0}),
        ),
        (
            "transform:rotation",
            serde_json::json!({"type": "float", "value": 3.0}),
        ),
        ("label", serde_json::json!({"type": "int", "value": 4})),
    ];
    let mut steps = Vec::new();
    for layer in &layers {
        for (attr, value) in &values {
            let params = serde_json::json!({"path": layer, "attr": attr, "value": value});
            let command = "attr.set".to_owned();
            steps.push(Step { command, params });
        }
    }
    if by == By::User {
        for step in steps {
            h.state_mut()
                .invoke(Invocation::with_params(step.command, step.params));
        }
        return;
    }
    let agent = AgentIdentity::new("claude").unwrap();
    let mut agent = AgentSession::new(agent, Permission::AnyLayer);
    let doc = &mut h.state_mut().doc;
    let (done, _) = doc.with_agent_workspace(&Selection::default, |ws| {
        agent.execute(ws, None, &steps).map(|_| ())
    });
    done.unwrap();
    assert_eq!(doc.stage().layer_stack().len(), 2);
}

fn ui_frame_times(count: usize) {
    // The app's main thread runs at the user-interactive QoS (performance
    // cores); without it the test thread shares cores with builds and its
    // frame times swing with the machine's load.
    #[cfg(target_os = "macos")]
    // SAFETY: sets the calling thread's own QoS class.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
    let mut app = Gui::new();
    let acceptance = count == 600;
    let times = |name| Times::new(name, acceptance);
    if !app.with_gpu() {
        assert!(!acceptance, "skin benchmark requires a GPU adapter");
        return;
    }
    if acceptance {
        let skin = std::env::var("BAE_SMOKE_SKIN").unwrap_or_else(|_| "adobe".into());
        let mut prefs = (*app.prefs.current()).clone();
        prefs.set(bae_prefs::keys::SKIN, skin.as_str());
        let selected = bae_ui::skin::selected(&prefs);
        let id = selected
            .as_ref()
            .map_or(bae_ui::skin::ADOBE, |s| s.id.as_str());
        assert_eq!(id, skin, "benchmark skin unavailable");
        app.prefs.set(prefs.clone()).unwrap();
        bae_ui::settings::apply(&prefs);
    }
    app.app.insert_resource(std::sync::Arc::new(
        bae_gpu::viewport::ViewportTextureRegistry::new(),
    ));
    let mut h = gui_with(app);
    let t = Instant::now();
    heavy_project(&mut h, count);
    let built = t.elapsed();
    pause(&mut h);
    if acceptance {
        assert_eq!(h.state().layers().len(), count);
        for _ in 0..30 {
            times("warmup").frame(&mut h, []);
        }
    }
    let mut report = vec![format!(
        "{} layers, built in {built:.2?}",
        h.state().layers().len()
    )];

    // Idle: nothing changes (the window repaints for an animation or a timer).
    let mut idle = times("idle");
    for _ in 0..60 {
        idle.frame(&mut h, []);
    }
    report.push(idle.report());

    // Scrub: drag the current-time indicator along the time ruler.
    // The second tick can be less than 120 pt from the left edge. Anchor
    // both ends of the drag in the ruler, above the work area handles.
    let ruler = h.get_by_label("Time Ruler").rect();
    let (y, x0) = (ruler.top() + 8., ruler.left() + ruler.width() * 0.2);
    let mut scrub = times("scrub");
    let start = egui::pos2(x0, y);
    scrub.frame(&mut h, [Event::PointerMoved(start)]);
    scrub.frame(&mut h, [button(start, true, PointerButton::Primary)]);
    let mut at_right = bae_model::Time::ZERO;
    for i in 1_i32..=120 {
        let x = x0 + (60 - (i - 60).abs()) as f32 * ruler.width() * 0.01;
        scrub.frame(&mut h, [Event::PointerMoved(egui::pos2(x, y))]);
        if i == 60 {
            at_right = h.state().now();
        }
    }
    let moved = h.state().now();
    scrub.frame(
        &mut h,
        [button(egui::pos2(x0, y), false, PointerButton::Primary)],
    );
    assert!(
        at_right > moved && moved > bae_model::Time::ZERO,
        "the playhead followed both directions of the scrub"
    );
    report.push(scrub.report());
    pause(&mut h);

    // Scroll the layer list down and back up.
    let first = rows(&h).first().copied().expect("layer rows");
    let over = first.center() + egui::vec2(100.0, 40.0);
    let mut scroll = times("scroll");
    scroll.frame(&mut h, [Event::PointerMoved(over)]);
    for i in 0..120 {
        let dy = if i < 60 { -60.0 } else { 60.0 };
        scroll.frame(
            &mut h,
            [Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    report.push(scroll.report());
    pause(&mut h);

    // Click layers one after another (selection: Effect Controls, viewer
    // handles, timeline highlight).
    let mut click = times("click");
    for i in 0..30 {
        let rows = rows(&h);
        let at = rows[i % rows.len()].center();
        click.frame(&mut h, [Event::PointerMoved(at)]);
        click.frame(&mut h, [button(at, true, PointerButton::Primary)]);
        click.frame(&mut h, [button(at, false, PointerButton::Primary)]);
        for _ in 0..3 {
            click.frame(&mut h, []);
        }
    }
    report.push(click.report());
    pause(&mut h);

    if acceptance {
        for name in ["project", "effect_controls", "properties"] {
            h.state_mut().workspace.show_panel(name);
            h.state_mut().workspace.focus_panel(name);
            settle(&mut h);
            assert_eq!(h.state().workspace.focused_kind().as_deref(), Some(name));
            let mut panel = times(name);
            for _ in 0..120 {
                panel.frame(&mut h, []);
            }
            report.push(panel.report());
        }
        println!("UI frame times, heavy project:\n  {}", report.join("\n  "));
        return;
    }

    // Right-click a layer (its context menu) and close it with Escape.
    let mut menu = times("menu");
    for i in 0..20 {
        let rows = rows(&h);
        let at = rows[(i * 3) % rows.len()].center();
        menu.frame(&mut h, [Event::PointerMoved(at)]);
        menu.frame(&mut h, [button(at, true, PointerButton::Secondary)]);
        menu.frame(&mut h, [button(at, false, PointerButton::Secondary)]);
        for _ in 0..3 {
            menu.frame(&mut h, []);
        }
        menu.frame(&mut h, key_events(Modifiers::NONE, Key::Escape));
        menu.frame(&mut h, []);
    }
    report.push(menu.report());
    pause(&mut h);

    // Drag the selected layer in the Composition viewer.
    let target = h.state().layers()[0].clone();
    h.state().session().lock().selected_layers = vec![target];
    settle(&mut h);
    let canvas = h
        .root()
        .query_all_by_label("Composition")
        .map(|n| n.rect())
        .max_by(|a, b| a.area().total_cmp(&b.area()))
        .expect("composition viewer");
    let from = canvas.center();
    let mut drag = times("drag");
    drag.frame(&mut h, [Event::PointerMoved(from)]);
    drag.frame(&mut h, [button(from, true, PointerButton::Primary)]);
    for i in 1..=90 {
        let d = egui::vec2((i % 30) as f32 * 4.0, (i % 15) as f32 * 3.0);
        drag.frame(&mut h, [Event::PointerMoved(from + d)]);
    }
    drag.frame(&mut h, [button(from, false, PointerButton::Primary)]);
    report.push(drag.report());

    pause(&mut h);

    // Nudge the selected layers with the arrow keys: one edit per press.
    let some: Vec<PrimPath> = h.state().layers().into_iter().take(5).collect();
    h.state().session().lock().selected_layers = some;
    settle(&mut h);
    let mut nudge = times("nudge");
    for i in 0..30 {
        let k = if i % 2 == 0 {
            Key::ArrowRight
        } else {
            Key::ArrowDown
        };
        for e in key_events(Modifiers::NONE, k) {
            nudge.frame(&mut h, [e]);
        }
        nudge.frame(&mut h, []);
    }
    report.push(nudge.report());

    // Undo and redo those edits.
    let mut undo = times("undo/redo");
    for i in 0..40 {
        let m = if i < 20 {
            Modifiers::COMMAND
        } else {
            Modifiers::COMMAND | Modifiers::SHIFT
        };
        for e in key_events(m, Key::Z) {
            undo.frame(&mut h, [e]);
        }
        undo.frame(&mut h, []);
    }
    report.push(undo.report());
    pause(&mut h);

    // Drag a property value: the first layer's Opacity (T) in the timeline.
    let first = h.state().layers()[0].clone();
    h.state().session().lock().selected_layers = vec![first];
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::T);
    settle(&mut h);
    let label = find_texts(&h, |t| t == "Opacity")
        .into_iter()
        .next()
        .expect("Opacity row");
    let value = find_texts(&h, |t| t.ends_with('%'))
        .into_iter()
        .filter(|r| (r.center().y - label.center().y).abs() < 4.0 && r.left() > label.right())
        .min_by(|a, b| a.left().total_cmp(&b.left()))
        .expect("Opacity value");
    let mut value_drag = times("value drag");
    let from = value.center();
    value_drag.frame(&mut h, [Event::PointerMoved(from)]);
    value_drag.frame(&mut h, [button(from, true, PointerButton::Primary)]);
    for i in 1..=90 {
        let d = egui::vec2(-((i % 45) as f32) * 2.0, 0.0);
        value_drag.frame(&mut h, [Event::PointerMoved(from + d)]);
    }
    value_drag.frame(&mut h, [button(from, false, PointerButton::Primary)]);
    report.push(value_drag.report());
    pause(&mut h);

    // Switch between the heavy comp and a small one (their timeline tabs).
    let heavy = h.state().active_comp().expect("comp");
    new_comp(&mut h);
    let small = h.state().active_comp().expect("second comp");
    let mut switch = times("switch");
    for i in 0..20 {
        let to = if i % 2 == 0 { &heavy } else { &small };
        h.state().session().lock().open_comp(to);
        for _ in 0..3 {
            switch.frame(&mut h, []);
        }
    }
    h.state().session().lock().open_comp(&heavy);
    settle(&mut h);
    report.push(switch.report());

    // Open and close a panel.
    let mut panels = times("panels");
    for _ in 0..10 {
        h.state_mut().invoke(Invocation::with_params(
            "window.panel",
            json!({"id": "brushes"}),
        ));
        for _ in 0..3 {
            panels.frame(&mut h, []);
        }
        h.state_mut().invoke(Invocation::new("window.close_panel"));
        for _ in 0..3 {
            panels.frame(&mut h, []);
        }
    }
    report.push(panels.report());
    pause(&mut h);

    // Every layer selected with its effects revealed (E), then scroll.
    key(&mut h, Modifiers::COMMAND, Key::A);
    let mut reveal = times("reveal E");
    for e in key_events(Modifiers::NONE, Key::E) {
        reveal.frame(&mut h, [e]);
    }
    for _ in 0..10 {
        reveal.frame(&mut h, []);
    }
    let over = timeline_header(&h).expect("timeline").center() + egui::vec2(100.0, 80.0);
    reveal.frame(&mut h, [Event::PointerMoved(over)]);
    for i in 0..60 {
        let dy = if i < 30 { -120.0 } else { 120.0 };
        reveal.frame(
            &mut h,
            [Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, dy),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    report.push(reveal.report());

    println!("UI frame times, heavy project:\n  {}", report.join("\n  "));
}
