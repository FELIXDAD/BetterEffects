use super::*;

fn tile(ui: &Ui, stage: &Stage, node: &PrimPath, chosen: Option<&PrimPath>, i: usize, rect: Rect) {
    let p = ui.painter();
    let y = rect.center().y - 3.5;
    let selected = chosen == Some(node);
    let on = enabled(stage, node);
    p.rect_filled(rect, 6., skin::BAR);
    if let Some((id, _)) = program(ui) {
        let photo = Rect::from_min_size(rect.min + vec2(5., 5.), vec2(74., 41.));
        p.image(
            id,
            photo,
            UV,
            if on {
                Color32::WHITE
            } else {
                Color32::from_gray(72)
            },
        );
    }
    p.rect_stroke(
        rect,
        6.,
        Stroke::new(
            if selected { 2. } else { 1. },
            if selected {
                Color32::from_rgb(244, 112, 85)
            } else {
                Color32::GRAY
            },
        ),
        StrokeKind::Inside,
    );
    p.text(
        pos2(rect.right() - 15., rect.bottom() - 10.),
        egui::Align2::CENTER_CENTER,
        format!("{:02}", i + 1),
        egui::FontId::proportional(11.),
        if on { Color32::WHITE } else { Color32::GRAY },
    );
    skin::glyph(
        ui,
        rect.left_bottom() + vec2(13., -10.),
        "color",
        skin::MUTED,
        0.65,
    );
    for x in [rect.left(), rect.right()] {
        for (dy, ink) in [(0., C::from_rgb(115, 201, 97)), (17., CYAN)] {
            p.circle_filled(pos2(x, y + dy), 4.6, skin::BAR);
            p.circle_filled(pos2(x, y + dy), 3.3, ink);
        }
    }
}

const MODES: [&str; 6] = [
    "Parallel mixer",
    "Normal",
    "Add",
    "Color",
    "Color burn",
    "Color dodge",
];

#[allow(clippy::too_many_arguments)]
pub(super) fn actions(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    clip: &PrimPath,
    nodes: &[PrimPath],
    node: &PrimPath,
    pending: Id,
    parallel: bool,
    layer: bool,
) {
    let Some(main) = routing::anchor(clip, node) else {
        return;
    };
    let Some(group) = routing::mixer(&main) else {
        return;
    };
    let input = bae_ui::suite::input::profile(4);
    let mut add = if parallel {
        Some(0)
    } else if layer {
        Some(1)
    } else {
        None
    };
    ui.menu_button("+ ▾", |ui| {
        for (i, key, name) in [
            (0, "node.parallel", "Add parallel node"),
            (1, "node.layer", "Add layer node"),
        ] {
            if ui.button(input.hint(ui.ctx(), key, tr(name))).clicked() {
                add = Some(i);
                ui.close();
            }
        }
        if routing::mode(cx.stage, &group).is_some()
            && ui.button(tr("Remove mixer and branches")).clicked()
        {
            cx.invoke_with(
                "grade.mix",
                json!({"clip":clip,"node":node,"action":"remove"}),
            );
            ui.close();
        }
        if let Ok(folder) = clip.child("masks") {
            let masks = cx
                .stage
                .children_of_type(&folder, &bae_model::PrimType::MASK);
            if !masks.is_empty() {
                ui.separator();
                ui.label(tr("Node window"));
                let current = cx
                    .stage
                    .prim(node)
                    .and_then(|v| v.value(bae_model::effect::MASK_ATTR))
                    .cloned();
                for mask in masks {
                    let selected = current == Some(Value::PrimRef(mask.clone()));
                    if ui
                        .selectable_label(selected, crate::name_of(cx.stage, &mask))
                        .clicked()
                    {
                        let group: Vec<_> = (!selected).then_some(mask).into_iter().collect();
                        cx.invoke_with("effect.set_masks", json!({"effect":node,"masks":group}));
                        ui.close();
                    }
                }
            }
        }
    })
    .response
    .on_hover_text(tr("Add parallel node"));
    if let Some(mode) = add {
        let at = nodes
            .iter()
            .rposition(|p| routing::anchor(clip, p).as_ref() == Some(&main))
            .map_or(nodes.len(), |i| i + 1);
        ui.data_mut(|d| d.insert_temp(pending, (at, nodes.len())));
        cx.invoke_with(
            "grade.mix",
            json!({"clip":clip,"node":node,"action":"add","mode":routing::MODES[mode]}),
        );
    }
}

fn wire(ui: &Ui, a: egui::Pos2, b: egui::Pos2) {
    let d = vec2((b.x - a.x).abs() * 0.43, 0.);
    ui.painter()
        .add(egui::epaint::CubicBezierShape::from_points_stroke(
            [a, a + d, b - d, b],
            false,
            C::TRANSPARENT,
            Stroke::new(1.5, C::from_gray(142)),
        ));
}

#[derive(Clone)]
struct Held {
    node: PrimPath,
    origin: egui::Pos2,
    wire: bool,
}

fn motion(
    ui: &Ui,
    cx: &mut PanelContext<'_>,
    clip: &PrimPath,
    node: &PrimPath,
    bounds: Rect,
    area: Rect,
    end: egui::Pos2,
) -> Rect {
    let profile = bae_ui::suite::input::profile(4);
    let offset = match cx.stage.prim(node).and_then(|v| v.value("grade:offset")) {
        Some(Value::Vec2([x, y])) => vec2(*x as f32, *y as f32),
        _ => egui::Vec2::ZERO,
    };
    let id = ui.id().with(("grade.drag", clip));
    let rect = bounds.translate(offset);
    let green = pos2(rect.right(), rect.top() + 29.);
    let (pos, start, down, cancel) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.secondary_pressed() || i.key_pressed(egui::Key::Escape),
        )
    });
    let hit = ui.interact(rect.expand(5.), ui.id().with(node), Sense::click_and_drag());
    if let Some(pos) = pos
        && start
        && hit.is_pointer_button_down_on()
    {
        let wire = pos.distance(green) <= 7.0;
        if (wire && profile.gesture("node_connect", "green_to_output"))
            || (!wire && profile.gesture("node_move", "primary_drag"))
        {
            ui.data_mut(|d| {
                d.insert_temp(
                    id,
                    Held {
                        node: node.clone(),
                        origin: pos,
                        wire,
                    },
                )
            });
        }
    }
    let Some(held) = ui
        .data(|d| d.get_temp::<Held>(id))
        .filter(|h| h.node == *node)
    else {
        return rect;
    };
    if cancel || pos.is_none() || !down {
        ui.data_mut(|d| d.remove::<Held>(id));
    }
    let Some(pos) = pos.filter(|_| !cancel) else {
        return rect;
    };
    if held.wire {
        wire(ui, green, pos);
        if pos.distance(end) <= 10. {
            ui.painter()
                .circle_stroke(end, 8., Stroke::new(1.7, C::LIGHT_GREEN));
            if !down {
                cx.invoke_with("grade.layout", json!({"clip":clip,"node":node}));
            }
        }
        return rect;
    }
    let delta = pos - held.origin;
    if delta.length() < profile.measured("node_drag").unwrap_or(1.) as f32 {
        return rect;
    }
    let next = rect.translate(delta);
    let min = next.min.clamp(
        area.min + vec2(6., 4.),
        area.max - next.size() - vec2(6., 4.),
    );
    let moved = Rect::from_min_size(min, rect.size());
    if !down && moved.min != rect.min {
        let d = moved.min - bounds.min;
        cx.invoke_with(
            "grade.layout",
            json!({"clip":clip,"node":node,"offset":[d.x,d.y]}),
        );
    }
    moved
}

pub(super) fn paint(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    s: &mut EditSession,
    clip: &PrimPath,
    nodes: &[PrimPath],
    chosen: Option<&PrimPath>,
    large: Rect,
) {
    let mut groups = Vec::<Vec<usize>>::new();
    for (i, node) in nodes.iter().enumerate() {
        if routing::anchor(clip, node).as_ref() == Some(node) || groups.is_empty() {
            groups.push(vec![i]);
        } else if let Some(group) = groups.last_mut() {
            group.push(i);
        }
    }
    let columns = groups.len() + groups.iter().filter(|g| g.len() > 1).count();
    let rows = groups.iter().map(Vec::len).max().unwrap_or(1);
    let output = routing::output(cx.stage, clip);
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let size = vec2(
                large.width().max(columns as f32 * 128. + 44.),
                large.height().max(rows as f32 * 84. + 12.),
            );
            let (space, _) = ui.allocate_exact_size(size, Sense::hover());
            let y = space.center().y - 4.;
            let mut start = pos2(space.left() + 10., y);
            let end = pos2(space.right() - 10., y);
            let mut x = space.center().x - 64. * columns as f32 + 22.;
            let mut connected = None;
            for group in groups {
                let main = &nodes[group[0]];
                let combine = pos2(x + 148., y);
                let source = start;
                for (row, &i) in group.iter().enumerate() {
                    let cy = y + (row as f32 - (group.len() - 1) as f32 * 0.5) * 84.;
                    let original = Rect::from_min_size(pos2(x, cy - 29.), vec2(84., 65.));
                    let rect = motion(ui, cx, clip, &nodes[i], original, space, end);
                    let green = pos2(rect.right(), rect.top() + 29.);
                    wire(ui, source, pos2(rect.left(), green.y));
                    if group.len() > 1 {
                        wire(ui, green, combine);
                    }
                    if output.as_ref() == Some(&nodes[i]) {
                        connected = Some(green);
                    }
                    let hit = ui.interact(
                        rect.expand(5.),
                        ui.id().with(("node.hover", &nodes[i])),
                        Sense::hover(),
                    );
                    hit.on_hover_text(crate::name_of(cx.stage, &nodes[i]));
                    let pressed = ui.input(|i| {
                        i.pointer.primary_pressed()
                            && i.pointer.interact_pos().is_some_and(|p| rect.contains(p))
                    });
                    if pressed
                        && ui.rect_contains_pointer(rect)
                        && bae_ui::suite::input::profile(4).gesture("node_select", "click")
                    {
                        s.effects = vec![nodes[i].clone()];
                    }
                    tile(ui, cx.stage, &nodes[i], chosen, i, rect);
                    start = green;
                }
                x += 128.;
                if group.len() > 1 {
                    let Some(mixer) = routing::mixer(main) else {
                        continue;
                    };
                    let Some(mode) = routing::mode(cx.stage, &mixer) else {
                        continue;
                    };
                    let r = Rect::from_center_size(combine + vec2(33., 0.), vec2(100., 29.));
                    let mut inside = skin::child(ui, r, main.as_str());
                    egui::ComboBox::from_id_salt(main)
                        .width(92.)
                        .selected_text(tr(MODES[mode]))
                        .show_ui(&mut inside, |ui| {
                            for (n, title) in MODES.iter().enumerate() {
                                if ui.selectable_label(mode == n, tr(title)).clicked() {
                                    cx.invoke_with(
                                        "grade.mix",
                                        json!({
                                            "clip": clip, "node": main, "action": "mode",
                                            "mode": routing::MODES[n]
                                        }),
                                    );
                                }
                            }
                        });
                    start = pos2(r.right(), y);
                    if output.as_ref() == Some(&mixer) {
                        connected = Some(start);
                    }
                    let hit = ui.interact(
                        Rect::from_center_size(start, vec2(14., 14.)),
                        ui.id().with(&mixer),
                        Sense::drag(),
                    );
                    ui.painter().circle_filled(start, 3.5, C::LIGHT_GREEN);
                    if let Some(p) = hit.interact_pointer_pos() {
                        if hit.dragged() {
                            wire(ui, start, p);
                        }
                        if hit.drag_stopped() && p.distance(end) <= 10. {
                            cx.invoke_with("grade.layout", json!({"clip":clip,"node":mixer}));
                        }
                    }
                    x += 128.;
                }
            }
            wire(ui, connected.unwrap_or(start), end);
            for at in [pos2(space.left() + 10., y), end] {
                ui.painter().circle_filled(at, 6., skin::BAR);
                ui.painter()
                    .circle_stroke(at, 5.5, Stroke::new(1.6, C::from_gray(171)));
                ui.painter()
                    .circle_filled(at, 3., C::from_rgb(131, 187, 115));
            }
        });
}
