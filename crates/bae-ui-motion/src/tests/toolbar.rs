//! A real toolbar press, move and release, including the paint before release.

use super::*;
use crate::tools::{Group, SharedTools, Tool};
use bae_ui::{theme::color, tr};

struct Bar {
    h: Harness,
    tools: SharedTools,
    panel: crate::ae_shells::ToolsPanel,
    time: f64,
}

impl Bar {
    fn frame(&mut self, pos: Pos2, pressed: Option<bool>) -> egui::FullOutput {
        let mut events = Vec::new();
        pointer(&mut events, pos, pressed);
        self.time += 0.02;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let h = &self.h;
        let mut frame = h.ctx.run_ui(input, |ui| {
            let id = PanelId::new("tools");
            let mut requests = PanelRequests::default();
            let mut cx = PanelContext::new(
                &id,
                "tools",
                &h.stage,
                &h.author,
                &h.resources,
                &mut requests,
            );
            self.panel.ui(ui, &mut cx);
        });
        frame.textures_delta.clear();
        frame
    }

    fn hold(group: Group) -> (Self, Pos2, Vec<Pos2>) {
        let tools = SharedTools::default();
        let mut bar = Self {
            h: Harness::new(),
            panel: crate::ae_shells::ToolsPanel::new(tools.clone()),
            tools,
            time: 0.0,
        };
        bae_ui::clicks::configure(&bar.h.ctx, None);
        bar.h.ctx.enable_accesskit();
        let first = group.members()[0];
        let button = |bar: &mut Self| {
            let frame = bar.frame(Pos2::ZERO, None);
            let tree = frame.platform_output.accesskit_update.unwrap();
            let label = tr(first.name());
            tree.nodes
                .into_iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap()
                .1
        };
        if first.is_camera() {
            let (_, solid, _) = bar.h.comp_with_layers();
            assert!(button(&mut bar).is_disabled(), "{group:?} in a 2D comp");
            bar.h.run(
                "attr.set",
                json!({"path":solid, "attr":"three_d", "value":Value::Bool(true)}),
            );
        }
        let tool = button(&mut bar);
        assert!(!tool.is_disabled(), "{group:?} must allow a long press");
        let b = tool.bounds().unwrap();
        let start = pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5);
        bar.frame(start, Some(true));
        bar.time += 0.4;
        bar.frame(start, None);
        bar.time += 0.2; // Let the menu finish fading in.
        let open = bar.frame(start, None);
        let rows = group
            .members()
            .iter()
            .map(|t| {
                project_columns::texts(&open.shapes, tr(t.name()))[0]
                    .1
                    .center()
            })
            .collect();
        (bar, start, rows)
    }
}

/// Inspect the actual toolbar meshes without changing the process-wide skin
/// under other tests. Only the default texture goes through theme adjustment.
#[test]
fn toolbar_swatches_keep_shape_colors_in_light_and_dark_themes() {
    use bae_ui::theme::{self, Appearance};
    use egui::epaint::Primitive;

    for gray in [0., 1., 0.35] {
        let rgba = [gray, gray, gray, 1.];
        let Paints {
            mut h,
            tools: panel,
            contents,
        } = Paints::new([rgba; 2]);
        for group in contents {
            let stroke = h.stage.children(&group)[1].clone();
            h.run(
                "attr.set",
                json!({"path":stroke, "attr":"color", "value":Value::Color(rgba)}),
            );
        }
        let mut bar = Bar {
            tools: crate::tools::shared(&h.resources),
            h,
            panel,
            time: 0.,
        };
        bar.frame(Pos2::ZERO, None);
        let out = bar.frame(Pos2::ZERO, None);
        let ctx = &bar.h.ctx;
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let expected = egui::Color32::from_gray((gray * 255.).round() as u8);
        for stroke in [false, true] {
            let id = egui::Id::new(("swatch", stroke));
            let r = ctx.data(|d| d.get_temp::<Rect>(id)).unwrap();
            let texture = prims
                .iter()
                .find_map(|p| {
                    let Primitive::Mesh(m) = &p.primitive else {
                        return None;
                    };
                    m.vertices
                        .iter()
                        .any(|v| r.contains(v.pos) && v.color == expected)
                        .then_some(m.texture_id)
                })
                .expect("shape color in the swatch");
            for a in [Appearance::Light, Appearance::Dark, Appearance::Darkest] {
                let shown = if texture == egui::TextureId::default() {
                    theme::adjust(expected, a)
                } else {
                    expected
                };
                assert_eq!(shown, expected, "recolored swatch: {a:?}, stroke={stroke}");
            }
        }
    }
}

#[test]
fn flyout_tracks_each_row_before_release() {
    for group in Group::ALL.into_iter().filter(|g| g.members().len() > 1) {
        let (mut bar, _, rows) = Bar::hold(group);
        for &at in &rows {
            let frame = bar.frame(at, None);
            let lit: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == color::ACCENT_DIM => Some(r.rect),
                    _ => None,
                })
                .collect();
            assert_eq!(lit.len(), 1, "held highlight: {group:?} at {at:?}");
            assert!(lit[0].contains(at));
            assert_eq!(bar.tools.current(), Tool::Selection);
        }
        bar.frame(rows[1], None);
        bar.frame(rows[1], Some(false));
        assert_eq!(bar.tools.current(), group.members()[1]);
        assert!(!egui::Popup::is_any_open(&bar.h.ctx));
    }
}

#[test]
fn flyout_keeps_open_after_dragging_out_or_back() {
    for back_to_button in [false, true] {
        let (mut bar, start, rows) = Bar::hold(Group::Shape);
        bar.frame(rows[1], None);
        let outside = if back_to_button {
            start
        } else {
            pos2(900.0, 400.0)
        };
        bar.frame(outside, None);
        bar.frame(outside, Some(false));
        assert!(egui::Popup::is_any_open(&bar.h.ctx), "release outside");
        assert_eq!(bar.tools.current(), Tool::Selection);
        let blank = pos2(970.0, 520.0);
        bar.frame(blank, Some(true));
        bar.frame(blank, Some(false));
        assert!(!egui::Popup::is_any_open(&bar.h.ctx));
    }
}

#[test]
fn flyout_stationary_release_allows_a_later_click() {
    let (mut bar, start, rows) = Bar::hold(Group::Shape);
    bar.time += 0.9;
    bar.frame(start, None);
    assert!(egui::Popup::is_any_open(&bar.h.ctx));
    bar.frame(start, Some(false));
    assert!(egui::Popup::is_any_open(&bar.h.ctx));
    bar.frame(rows[2], Some(true));
    bar.frame(rows[2], Some(false));
    assert_eq!(bar.tools.current(), Tool::Ellipse);
}

#[test]
fn flyout_width_fits_the_longest_name_and_shortcut() {
    for group in Group::ALL.into_iter().filter(|g| g.members().len() > 1) {
        let (mut bar, _, rows) = Bar::hold(group);
        let frame = bar.frame(rows[0], None);
        let row = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == color::ACCENT_DIM => Some(r.rect),
                _ => None,
            })
            .unwrap();
        let texts = project_columns::texts(&frame.shapes, "");
        let mut widest = 0.0_f32;
        for tool in group.members() {
            let (_, name, clip) = texts.iter().find(|t| t.0 == tr(tool.name())).unwrap();
            assert!(clip.contains_rect(*name));
            let key = texts.iter().find(|(_, r, _)| {
                (r.center().y - name.center().y).abs() < 1.0 && r.left() > name.left()
            });
            let key_width = key.map_or(0.0, |(_, r, clip)| {
                assert!(clip.contains_rect(*r) && r.left() - name.right() >= 19.0);
                r.width()
            });
            widest = widest.max(name.width() + key_width);
        }
        let expected = 220.0_f32.max((36.0 + widest + 20.0 + 8.0).ceil());
        println!("{group:?} row={} expected={expected}", row.width());
        assert!(
            (row.width() - expected).abs() <= 1.0,
            "oversized flyout: {group:?} {}",
            row.width()
        );
    }
}
