//! The Tracker, including a docked stack narrower than its preferred width.
use super::*;
use bae_model::{AuthorId, CommandRegistry, FrameRate, Time};
use bae_ui::{PanelId, PanelRequests};
use egui::{Pos2, Rect, accesskit::Role, vec2};

#[test]
fn tracker_shrinks_fields_before_scrolling() {
    // Translation settings are process-wide. Other panel tests use English.
    const CHILD: &str = "BAE_TEST_TRACKER_RESIZE";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tracker::layout::tracker_shrinks_fields_before_scrolling",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    bae_ui::i18n::register(crate::ae_shells::ZH);
    bae_ui::i18n::register(crate::panels::ZH);
    bae_ui::i18n::register(dialogs::ZH);
    bae_ui::i18n::register(&[("Method:", "方法:")]);
    for lang in [bae_ui::Lang::Zh, bae_ui::Lang::En] {
        bae_ui::i18n::set_lang(lang);
        check_layout(lang);
    }
}

fn check_layout(lang: bae_ui::Lang) {
    let author = AuthorId::new("user:tracker").unwrap();
    let mut scene = bae_render::fixture::SceneBuilder::new();
    let comp = scene
        .comp("Main", 192, 108, FrameRate::FPS_30, Time::ONE_SECOND)
        .unwrap();
    let layer = scene
        .solid_layer(&comp, "Plate", [1.; 4], [192, 108], [96., 54.])
        .unwrap();
    let mut stage = scene.into_stage();
    let mut commands = CommandRegistry::with_builtins();
    bae_motion::register_commands(&mut commands);
    let mut resources = Resources::new();
    let session = crate::SharedSession::default();
    session.lock().open_comp(&comp);
    resources.insert(session);
    let state = Shared::default();
    state.lock().unwrap().source = Some(layer.clone());
    resources.insert(state.clone());
    let ctx = egui::Context::default();
    bae_ui::theme::apply(&ctx);
    ctx.enable_accesskit();
    let id = PanelId::new("tracker");
    let mut panel = TrackerPanel::default();
    for count in 0..=2 {
        if count > 0 {
            let path = commands
                .execute(
                    &mut stage,
                    &author,
                    "tracker.create",
                    json!({"layer":layer,"center":[96,54]}),
                )
                .unwrap()
                .output;
            if count == 2 {
                let mode = Value::Enum("perspective".into());
                commands
                    .execute(
                        &mut stage,
                        &author,
                        "tracker.configure",
                        json!({"tracker": path, "values": {"track_type": mode}}),
                    )
                    .unwrap();
            }
            state.lock().unwrap().current = Some(PrimPath::new(path.as_str().unwrap()).unwrap());
        }
        for scale in [1.0, 1.25, 1.5, 2.0] {
            // Resize in both directions. The scrollbar may come and go,
            // but no control should disappear or change rows, even for one frame.
            let mut rows = None;
            let minimum = std::cell::Cell::new(0.0);
            for step in [35, 174, -1, 0, 1, 245, 520, 245, 1, 0, -1, 174, 35] {
                let width = if step <= 1 {
                    minimum.get() + step as f32
                } else {
                    step as f32
                };
                let mut raw = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 420.0))),
                    ..Default::default()
                };
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let mut frame = |input| {
                    ctx.run_ui(input, |ui| {
                        let mut requests = PanelRequests::default();
                        let mut cx = PanelContext::new(
                            &id,
                            "Tracker",
                            &stage,
                            &author,
                            &resources,
                            &mut requests,
                        );
                        panel.ui(ui, &mut cx);
                        minimum.set(panel.tab(&cx).min_size.x);
                        if width == 174.0 {
                            assert_eq!(
                                panel.tab(&cx).min_size.x <= width,
                                lang == bae_ui::Lang::Zh,
                                "dock minimum at {scale}x in {lang:?}"
                            );
                        }
                        assert!(
                            ui.min_rect().width() <= width + 1.0,
                            "{width}pt at {scale}x"
                        );
                    })
                };
                let mut out = frame(raw.clone());
                out.textures_delta.clear();
                let update = out.platform_output.accesskit_update.unwrap();
                let field = |name, role| {
                    update
                        .nodes
                        .iter()
                        .find(|(_, n)| n.role() == role && n.label() == Some(tr(name)))
                        .map(|(_, n)| n)
                        .unwrap_or_else(|| panic!("missing {name}"))
                };
                let scrolling = update
                    .nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::ScrollBar);
                if width == 174.0 {
                    assert_eq!(scrolling, lang == bae_ui::Lang::En, "{lang:?} at {scale}x");
                }
                assert_eq!(
                    scrolling,
                    width < minimum.get(),
                    "{lang:?} at {width}pt, {scale}x"
                );
                let source = field("Motion Source:", Role::ComboBox).bounds().unwrap();
                for label in ["Current Track:", "Track Type:"] {
                    let control = field(label, Role::ComboBox);
                    assert_eq!(control.is_disabled(), count == 0, "{label}");
                    assert_eq!(control.bounds().unwrap().x0, source.x0);
                    assert_eq!(control.bounds().unwrap().x1, source.x1);
                }
                let mut tops = vec![source.y0];
                for [left, right] in [
                    ["Track Camera", "Warp Stabilizer"],
                    ["Track Motion", "Stabilize Motion"],
                    ["Edit Target...", "Options..."],
                    ["Reset", "Apply"],
                ] {
                    let a = field(left, Role::Button).bounds().unwrap();
                    let b = field(right, Role::Button).bounds().unwrap();
                    assert!(a.x1 < b.x0 && a.y0 == b.y0 && a.width() == b.width());
                    assert_eq!(b.x1, source.x1);
                    if !scrolling {
                        assert!(
                            a.x0 >= 0. && b.x1 <= f64::from(width),
                            "{right} at {width}pt, {scale}x: {b:?}"
                        );
                    }
                    tops.push(a.y0);
                }
                assert_eq!(rows.get_or_insert_with(|| tops.clone()), &tops);
                if width == 520.0 {
                    for (label, role) in [
                        ("Options...", Role::Button),
                        ("Current Track:", Role::ComboBox),
                    ] {
                        let rect = field(label, role).bounds().unwrap();
                        let pos = egui::pos2(
                            ((rect.x0 + rect.x1) / 2.0) as f32,
                            ((rect.y0 + rect.y1) / 2.0) as f32,
                        );
                        for pressed in [true, false] {
                            raw.events = vec![
                                egui::Event::PointerMoved(pos),
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ];
                            frame(raw.clone()).drop_without_applying_deltas();
                        }
                        if role == Role::Button {
                            assert_eq!(state.lock().unwrap().dialog.take().is_some(), count > 0);
                        } else {
                            assert_eq!(egui::Popup::is_any_open(&ctx), count > 0);
                            egui::Popup::close_all(&ctx);
                        }
                    }
                }
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if width < 520.0
                            && [
                                source,
                                field("Current Track:", Role::ComboBox).bounds().unwrap(),
                                field("Track Type:", Role::ComboBox).bounds().unwrap(),
                            ]
                            .iter()
                            .any(|r| {
                                f64::from(t.pos.x) >= r.x0
                                    && f64::from(t.pos.y) >= r.y0
                                    && f64::from(t.pos.y) < r.y1
                            })
                        {
                            continue;
                        }
                        assert!(
                            !t.galley.elided,
                            "{} at {width}pt, {scale}x",
                            t.galley.text()
                        );
                    }
                }
            }
        }
    }
}
