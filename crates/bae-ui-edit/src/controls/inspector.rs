//! The edit-page inspector uses the editing session's normal clip evaluator,
//! scrub buffer and clip-time keyframes. Only presentation and units differ.
use super::{
    At, Clip, ControlsSide, Do, Edit, EditSession, Evaluator, KeyLanes, LEVEL, PanelContext, SCALE,
    Side, Span, Value, effects_of, json, shown, source_size, tr,
};
use crate::leonardo::primaries::number;
use bae_ui::suite::leonardo as skin;
use egui::{Align2, Color32 as C, Id, Rangef, Rect, Sense, Stroke, Ui, pos2, vec2};

pub(crate) fn register() {
    bae_ui::i18n::register(&[
        ("Inspector effects", "特效"),
        ("Inspector transition", "转场"),
        ("Inspector image", "图像"),
        ("Inspector file", "文件"),
        ("Transform", "变换"),
        ("Cropping", "裁切"),
        ("Crop Left", "左侧裁切"),
        ("Crop Right", "右侧裁切"),
        ("Crop Top", "顶部裁切"),
        ("Crop Bottom", "底部裁切"),
        ("Dynamic zoom", "动态缩放"),
        ("Composite", "合成"),
        ("Speed change", "变速"),
        ("Speed", "速度"),
        ("Zoom", "缩放"),
        ("Rotation angle", "旋转角度"),
        ("Pan", "声像"),
        ("Link axes", "联动坐标轴"),
        ("Toggle keyframe", "切换关键帧"),
        ("No effects", "无特效"),
        ("Clip duration", "片段时长"),
        ("Frame size", "画面尺寸"),
    ]);
}

fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}

fn group(ui: &mut Ui, label: &str, open: bool) -> bool {
    let r = row(ui, 30.);
    let id = ui.id().with(("inspector.group", label));
    let hit = ui.interact(r, id, Sense::click());
    let mut expanded = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(open);
    if hit.clicked() {
        expanded = !expanded;
        ui.data_mut(|d| d.insert_temp(id, expanded));
    }
    let p = ui.painter();
    p.rect_filled(r, 0., if hit.hovered() { skin::TOP } else { skin::TOOL });
    p.hline(r.x_range(), r.top(), Stroke::new(1., skin::EDGE));
    let c = r.left_center() + vec2(13., 0.);
    let points = if expanded {
        [(-4., -2.), (0., 2.), (4., -2.)]
    } else {
        [(-2., -4.), (2., 0.), (-2., 4.)]
    };
    p.add(egui::Shape::line(
        points.map(|(x, y)| c + vec2(x, y)).to_vec(),
        Stroke::new(1.3, skin::TEXT),
    ));
    skin::label(
        ui,
        c + vec2(14., 0.),
        Align2::LEFT_CENTER,
        tr(label),
        12.,
        skin::TEXT,
    );
    expanded
}

fn slider(ui: &Ui, id: Id, rail: Rect, v: f64, range: [f64; 2]) -> Option<(f64, bool)> {
    if rail.width() < 16. {
        return None;
    }
    let [min, max] = range;
    let x = rail.left() + rail.width() * ((v - min) / (max - min)).clamp(0., 1.) as f32;
    let hit = ui.interact(rail, id, Sense::click_and_drag());
    let y = rail.center().y;
    ui.painter()
        .hline(rail.x_range(), y, Stroke::new(2., skin::EDGE));
    ui.painter().circle_filled(
        pos2(x, y),
        4.,
        if hit.hovered() {
            skin::TEXT
        } else {
            skin::MUTED
        },
    );
    if (hit.clicked() || hit.dragged() || hit.drag_stopped())
        && let Some(cursor) = hit.interact_pointer_pos()
    {
        let t = ((cursor.x - rail.left()) / rail.width()).clamp(0., 1.);
        return Some((min + f64::from(t) * (max - min), !hit.dragged()));
    }
    None
}

fn control(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    side: &mut Side<'_>,
    clip: &Clip,
    name: &str,
    attr: &str,
    default: Value,
    range: [f64; 2],
) {
    let now = side.session.playhead();
    let prim = &clip.path;
    let id = ui.id().with((prim, attr));
    let is_speed = attr == "speed";
    let value = if is_speed {
        Value::Float(
            ui.data(|d| d.get_temp::<f64>(id))
                .unwrap_or(clip.place.speed),
        )
    } else {
        side.preview(prim, attr)
            .or_else(|| side.value(cx.stage, prim, attr, now))
            .unwrap_or_else(|| default.clone())
    };
    let r = row(ui, 26.);
    let c = r.center().y;
    let label = r.with_max_x(r.left() + (r.width() * 0.30).min(106.));
    let content = r
        .with_min_x(label.right() + 8.)
        .with_max_x(r.right() - 51.)
        .shrink2(vec2(0., 4.));
    let reset = Rect::from_center_size(pos2(r.right() - 14., c), vec2(22., 22.));
    let key = Rect::from_center_size(pos2(r.right() - 37., c), vec2(20., 20.));
    skin::label(
        ui,
        label.right_center(),
        Align2::RIGHT_CENTER,
        tr(name),
        11.,
        skin::TEXT,
    );
    let at = At { prim, attr, now };
    if !is_speed {
        let own = side.key_time(cx.stage, prim, now);
        let view = cx.stage.prim(prim);
        let spec = view.as_ref().and_then(|v| v.attr(attr));
        let on = spec.is_some_and(|s| s.keyframes.contains_key(&own));
        let hit = ui
            .interact(key, id.with("key"), Sense::click())
            .on_hover_text(tr("Toggle keyframe"));
        let ink = if on {
            skin::RED
        } else if hit.hovered() {
            skin::TEXT
        } else {
            skin::MUTED
        };
        skin::glyph(ui, key.center(), "diamond", ink, 0.64);
        if on {
            ui.painter().circle_filled(key.center(), 2.6, ink);
        }
        if hit.clicked() {
            if on {
                side.act(cx, Do::Key { at, to: None });
            } else {
                cx.invoke_with(
                    "attr.set_at",
                    json!({"path":prim,"attr":attr,"time":own,"auto_key":true,"value":value}),
                );
            }
        }
    }
    let hit = ui
        .interact(reset, id.with("reset"), Sense::click())
        .on_hover_text(tr("Reset"));
    skin::glyph(
        ui,
        reset.center(),
        "reset",
        if hit.hovered() {
            skin::TEXT
        } else {
            skin::MUTED
        },
        0.75,
    );
    let clear = hit.clicked()
        || (ui
            .interact(label, id.with("name"), Sense::click())
            .double_clicked()
            && bae_ui::suite::input::profile(4).gesture("reset_label", "double_click"));
    let mut changed = None;
    match (&value, &default) {
        (Value::Vec2(xy), Value::Vec2(center)) => {
            let scale = attr == SCALE;
            let gap = if scale { 22. } else { 8. };
            let w = (content.width() - gap) * 0.5;
            let lock = id.with("locked");
            let mut linked = scale
                && ui
                    .data(|d| d.get_temp::<bool>(lock))
                    .unwrap_or(xy[0] == xy[1]);
            if scale {
                let b = Rect::from_center_size(content.center(), vec2(20., 20.));
                let hit = ui
                    .interact(b, lock, Sense::click())
                    .on_hover_text(tr("Link axes"));
                if hit.clicked() {
                    linked = !linked;
                    ui.data_mut(|d| d.insert_temp(lock, linked));
                }
                for x in [-2.7, 2.7] {
                    ui.painter().circle_stroke(
                        b.center() + vec2(x, 0.),
                        3.8,
                        Stroke::new(1.2, if linked { skin::TEXT } else { C::from_gray(98) }),
                    );
                }
            }
            for i in 0..2 {
                let cell = content
                    .with_min_x(content.left() + i as f32 * (w + gap))
                    .with_max_x(content.left() + i as f32 * (w + gap) + w);
                let field = cell.with_min_x(cell.left() + 12.);
                let sign = if i == 0 { 1. } else { -1. };
                let shown = if scale {
                    xy[i] / 100.
                } else {
                    (xy[i] - center[i]) * sign
                };
                skin::label(
                    ui,
                    cell.left_center(),
                    Align2::LEFT_CENTER,
                    if i == 0 { "X" } else { "Y" },
                    10.,
                    skin::MUTED,
                );
                ui.painter().rect_filled(field, 2., skin::BAR);
                if let Some((v, commit)) = number(
                    ui,
                    field,
                    id.with(i),
                    shown,
                    if scale { 3 } else { 1 },
                    skin::TEXT,
                ) {
                    let mut next = *xy;
                    next[i] = if scale {
                        (100. * v).clamp(-100000., 100000.)
                    } else {
                        center[i] + v * sign
                    };
                    if linked {
                        next[1 - i] = next[i];
                    }
                    changed = Some((Value::Vec2(next), commit));
                }
            }
        }
        _ => {
            let Some(v) = value.as_f64() else { return };
            let field = content.with_min_x((content.right() - 55.).max(content.left()));
            ui.painter().rect_filled(field, 2., skin::BAR);
            let rail = content.with_max_x(field.left() - 12.).shrink2(vec2(3., 0.));
            if let Some((v, commit)) = number(ui, field, id.with("numeric"), v, 2, skin::TEXT)
                .or_else(|| slider(ui, id.with("rail"), rail, v, range))
            {
                changed = Some((Value::Float(v.clamp(range[0], range[1])), commit));
            }
        }
    }
    if clear {
        changed = Some((default, true));
    }
    if let Some((value, commit)) = changed {
        if is_speed {
            if commit {
                ui.data_mut(|d| d.remove::<f64>(id));
                cx.invoke_with(
                    "clip.set_speed",
                    json!({"clips":[prim],"speed":value.as_f64()}),
                );
            } else if let Some(v) = value.as_f64() {
                ui.data_mut(|d| d.insert_temp(id, v));
            }
        } else {
            side.edit(
                cx,
                prim,
                attr,
                now,
                if commit {
                    Edit::Commit(value)
                } else {
                    Edit::Live(value)
                },
            );
        }
    }
}

fn info(ui: &mut Ui, label: &str, value: String) {
    let r = row(ui, 24.).shrink2(vec2(12., 0.));
    skin::label(
        ui,
        r.left_center(),
        Align2::LEFT_CENTER,
        tr(label),
        11.,
        skin::MUTED,
    );
    ui.painter()
        .with_clip_rect(r.with_min_x(r.left() + 70.))
        .text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            value,
            egui::FontId::proportional(11.),
            skin::TEXT,
        );
}

pub(super) fn show(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    session: &mut EditSession,
    eval: &mut Evaluator,
    lanes: &mut KeyLanes,
) {
    let area = ui.available_rect_before_wrap();
    if area.width() < 150. || area.height() < 50. {
        return;
    }
    let (tabs, body) = area.split_top_bottom_at_y(area.top() + 43.);
    ui.painter().rect_filled(tabs, 0., skin::DARK);
    let id = ui.id().with("inspector.page");
    let clips = shown(session);
    let audio_only = clips.as_ref().is_some_and(|c| c[0].is_none());
    let mut tab = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or(usize::from(audio_only));
    for (i, (icon, label)) in [
        ("clips", "Video"),
        ("audio", "Audio"),
        ("fx", "Inspector effects"),
        ("split", "Inspector transition"),
        ("gallery", "Inspector image"),
        ("info", "Inspector file"),
    ]
    .into_iter()
    .enumerate()
    {
        let w = tabs.width() / 6.;
        let r = Rect::from_min_size(tabs.min + vec2(w * i as f32, 0.), vec2(w, tabs.height()));
        let hit = ui
            .interact(r, id.with(i), Sense::click())
            .on_hover_text(tr(label));
        if hit.clicked() {
            if matches!(i, 3 | 4) {
                cx.notice(tr("Not implemented yet."));
            } else {
                tab = i;
                ui.data_mut(|d| d.insert_temp(id, tab));
            }
        }
        let ink = if tab == i || hit.hovered() {
            skin::TEXT
        } else {
            skin::MUTED
        };
        if tab == i {
            ui.painter()
                .hline(r.x_range(), r.bottom() - 1., Stroke::new(2., skin::RED));
        }
        skin::glyph(ui, r.center_top() + vec2(0., 13.), icon, ink, 0.82);
        skin::label(
            ui,
            r.center_bottom() - vec2(0., 12.),
            Align2::CENTER_CENTER,
            tr(label),
            10.5,
            ink,
        );
    }
    let Some((clips, t)) = clips.zip(session.timeline().cloned()) else {
        skin::center(ui, body, tr("Choose a clip"), 12., skin::MUTED);
        return;
    };
    let Some(clip) = clips.get(tab).and_then(Option::as_ref).or_else(|| {
        if tab >= 2 {
            clips.iter().flatten().next()
        } else {
            None
        }
    }) else {
        skin::center(ui, body, tr("Choose a clip"), 12., skin::MUTED);
        return;
    };
    let span = Span {
        whole: bae_model::TimeRange {
            start: clip.place.start(),
            end: clip.place.end(),
        },
        now: session.playhead(),
        rate: t.sequence.frame_rate,
        zero: t.sequence.start_timecode,
        x: Rangef::new(body.left(), body.right()),
    };
    let size = t.sequence.size;
    let rate = t.sequence.frame_rate;
    let mut side = Side {
        session,
        timeline: t,
        eval,
        lanes,
        span,
        beside: 0.,
    };
    let mut inner = skin::child(ui, body, "edit.inspector");
    egui::ScrollArea::vertical()
        .id_salt(("inspector", tab))
        .auto_shrink([false, false])
        .show(&mut inner, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let attr = |ui: &mut Ui,
                        cx: &mut PanelContext<'_>,
                        side: &mut Side<'_>,
                        name: &str,
                        key: &str,
                        v: f64,
                        range| {
                control(ui, cx, side, clip, name, key, Value::Float(v), range)
            };
            match tab {
                0 => {
                    if group(ui, "Transform", true) {
                        let half = |size: [u32; 2]| Value::Vec2(size.map(|v| v as f64 / 2.));
                        let source = source_size(cx.stage, clip).unwrap_or(size);
                        control(
                            ui,
                            cx,
                            &mut side,
                            clip,
                            "Zoom",
                            SCALE,
                            Value::Vec2([100., 100.]),
                            [0., 100000.],
                        );
                        control(
                            ui,
                            cx,
                            &mut side,
                            clip,
                            "Position",
                            "transform:position",
                            half(size),
                            [-100000., 100000.],
                        );
                        attr(
                            ui,
                            cx,
                            &mut side,
                            "Rotation angle",
                            "transform:rotation",
                            0.,
                            [-360., 360.],
                        );
                        control(
                            ui,
                            cx,
                            &mut side,
                            clip,
                            "Anchor Point",
                            "transform:anchor_point",
                            half(source),
                            [-100000., 100000.],
                        );
                    }
                    if group(ui, "Cropping", false) {
                        for (label, key) in [
                            ("Crop Left", "crop:left"),
                            ("Crop Right", "crop:right"),
                            ("Crop Top", "crop:top"),
                            ("Crop Bottom", "crop:bottom"),
                        ] {
                            attr(ui, cx, &mut side, label, key, 0., [0., 100.]);
                        }
                    }
                    if group(ui, "Dynamic zoom", false) {
                        let note = row(ui, 24.);
                        skin::center(ui, note, tr("Not implemented yet."), 11., skin::MUTED);
                    }
                    if group(ui, "Composite", true) {
                        attr(
                            ui,
                            cx,
                            &mut side,
                            "Opacity",
                            "transform:opacity",
                            100.,
                            [0., 100.],
                        );
                    }
                    if group(ui, "Speed change", false) {
                        attr(ui, cx, &mut side, "Speed", "speed", 100., [0.01, 1000.]);
                    }
                }
                1 => {
                    if group(ui, "Audio", true) {
                        attr(ui, cx, &mut side, "Volume", LEVEL, 0., [-96., 15.]);
                        attr(ui, cx, &mut side, "Pan", "audio:pan", 0., [-100., 100.]);
                    }
                }
                2 => {
                    let effects = effects_of(cx.stage, &clip.path);
                    if effects.is_empty() {
                        skin::center(ui, body, tr("No effects"), 12., skin::MUTED);
                    }
                    for effect in effects {
                        let r = row(ui, 28.).shrink2(vec2(10., 0.));
                        let on = cx
                            .stage
                            .prim(&effect)
                            .and_then(|v| v.value("enabled")?.as_bool())
                            .unwrap_or(true);
                        let name = cx
                            .stage
                            .prim(&effect)
                            .and_then(|v| v.value("match_name")?.as_str().map(str::to_owned))
                            .unwrap_or_else(|| crate::name_of(cx.stage, &effect));
                        skin::label(
                            ui,
                            r.left_center() + vec2(23., 0.),
                            Align2::LEFT_CENTER,
                            name,
                            11.,
                            skin::TEXT,
                        );
                        ui.painter().circle_filled(
                            r.left_center() + vec2(8., 0.),
                            4.,
                            if on { skin::RED } else { skin::MUTED },
                        );
                        if ui
                            .interact(r, ui.id().with(&effect), Sense::click())
                            .on_hover_text(tr("Bypass"))
                            .clicked()
                        {
                            cx.invoke_with(
                                "effect.set_enabled",
                                json!({"effects":[effect],"enabled":!on}),
                            );
                        }
                    }
                }
                _ => {
                    info(ui, "Name", clip.name.clone());
                    info(
                        ui,
                        "Clip duration",
                        crate::timecode::timecode(rate, clip.place.duration()),
                    );
                    if let Some([w, h]) = source_size(cx.stage, clip) {
                        info(ui, "Frame size", format!("{w} × {h}"));
                    }
                }
            }
        });
}
