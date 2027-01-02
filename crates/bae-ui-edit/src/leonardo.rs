//! The color page controls the effects on the selected timeline clip. The program
//! monitor, scopes and timeline all see the same clip time and uncommitted scrub.
use crate::{EditSession, SharedEdit, pictures::Pictures};
use bae_app::AppBuilder;
use bae_edit::query::{Clip, TrackKind};
use bae_model::{PrimPath, Stage, Time, Value, effect::param_attr};
use bae_ui::suite::leonardo as skin;
use bae_ui::{Panel, PanelContext, PanelKind, tr};
use bae_ui_panels::values::Scrub;
use egui::{Align2, Color32 as C};
use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;

const LUMETRI: &str = "ADBE Lumetri";
const CYAN: Color32 = Color32::from_rgb(99, 191, 241);
const LINE: Stroke = Stroke {
    width: 1.,
    color: Color32::from_gray(77),
};
const UV: Rect = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));

#[derive(Clone, Copy)]
enum Kind {
    Nodes,
    Clips,
    Wheels,
    Curves,
    Stills,
}

pub fn register(app: &mut AppBuilder) {
    bae_ui::i18n::register(&[
        ("Add node", "添加节点"),
        ("Add Lumetri", "添加 Lumetri"),
        ("Choose a clip", "请选择片段"),
        ("No color node", "还没有调色节点"),
        ("Grab still", "抓取静帧"),
        ("Master", "主曲线"),
        ("Exposure", "曝光度"),
        ("Contrast", "对比度"),
        ("Saturation", "饱和度"),
        ("Shadows", "阴影"),
        ("Midtones", "中间调"),
        ("Highlights", "高光"),
        ("Move earlier", "向前移动"),
        ("Move later", "向后移动"),
        ("Bypass", "旁路"),
        ("Enable node", "启用节点"),
        ("Remove node", "删除节点"),
        ("Grade", "调色"),
        ("Stills album", "静帧"),
        ("Albums", "相册"),
        ("Split screen", "分屏"),
        ("Compare frames", "划像"),
        ("Viewer guides", "检视器参考线"),
        ("Previous clip", "上一个片段"),
        ("Next clip", "下一个片段"),
        ("Play reverse", "倒放"),
        ("Loop playback", "循环"),
        ("Color match", "色彩匹配"),
        ("HDR grade", "HDR调色"),
        ("RGB Mixer", "RGB混合器"),
        ("Motion Effects", "运动特效"),
        ("Color slicer", "色彩切片器"),
        ("Color warper", "色彩扭曲器"),
        ("Qualifier", "限定器"),
        ("Tracker", "跟踪器"),
        ("Smart mask", "AI神奇遮罩"),
        ("Key", "键"),
        ("Sizing", "调整大小"),
        ("Stereo", "立体"),
        ("Information", "信息"),
        ("Still gallery is session only", "静帧只保留到关闭工程"),
    ]);
    for (id, title, kind) in [
        ("grade.nodes", "Color nodes", Kind::Nodes),
        ("grade.wheels", "Color wheels", Kind::Wheels),
        ("grade.curves", "Curves", Kind::Curves),
        ("grade.stills", "Stills", Kind::Stills),
        ("grade.clips", "Clips", Kind::Clips),
    ] {
        let panel = PanelKind::new(title, move |_| {
            Box::new(Grade {
                kind,
                pictures: Default::default(),
                stills: Vec::new(),
                sequence: None,
                channel: 0,
            })
        });
        app.register(id, panel).expect("unique color panel");
    }
}
struct Grade {
    kind: Kind,
    pictures: Pictures,
    stills: Vec<egui::TextureHandle>,
    sequence: Option<PrimPath>,
    channel: usize,
}
fn program(ui: &Ui) -> Option<(egui::TextureId, Rect)> {
    ui.ctx().data(|d| d.get_temp(Id::new("grade.image")))
}

fn clips(s: &EditSession) -> Vec<Clip> {
    let Some(t) = s.timeline() else {
        return Vec::new();
    };
    let mut list = t
        .clips()
        .filter(|(index, _)| t.tracks[*index].info.kind == TrackKind::Video)
        .map(|(_, c)| c.clone())
        .collect::<Vec<_>>();
    list.sort_by_key(|c| c.place.start());
    list
}

fn add(cx: &mut PanelContext<'_>, clip: &PrimPath) {
    cx.invoke_with(
        "effect.apply",
        json!({"layers":[clip],"match_name":LUMETRI}),
    );
}

fn is_grade(stage: &Stage, path: &PrimPath) -> bool {
    stage
        .prim(path)
        .and_then(|v| v.value("match_name"))
        .and_then(Value::as_str)
        == Some(LUMETRI)
}

impl Panel for Grade {
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let Some(session) = cx.resources.get::<SharedEdit>().cloned() else {
            return;
        };
        let mut s = session.lock();
        s.sync(cx.stage);
        if self.sequence != s.active {
            self.sequence = s.active.clone();
            self.stills.clear();
        }
        let all = clips(&s);
        let at = s.playhead();
        let clip = all
            .iter()
            .find(|c| s.selected.contains(&c.path))
            .or_else(|| all.iter().find(|c| c.place.contains(at)))
            .or_else(|| all.first());
        if matches!(self.kind, Kind::Clips) {
            self.strip(ui, cx, &mut s, &all, clip);
            return;
        }
        if matches!(self.kind, Kind::Stills) {
            self.gallery(ui, cx);
            return;
        }
        let Some(clip) = clip else {
            ui.label(tr("Choose a clip"));
            return;
        };
        let nodes = bae_motion::effect::effects_of(cx.stage, &clip.path);
        let choice = s
            .effects
            .iter()
            .find(|e| nodes.contains(e))
            .or_else(|| nodes.iter().find(|e| is_grade(cx.stage, e)))
            .or_else(|| nodes.first())
            .cloned();
        if matches!(self.kind, Kind::Nodes) {
            nodes_ui(ui, cx, &mut s, clip, &nodes, choice.as_ref());
            return;
        }
        let Some(path) = choice.filter(|p| is_grade(cx.stage, p)) else {
            ui.label(tr("No color node"));
            if ui.button(tr("Add Lumetri")).clicked() {
                add(cx, &clip.path);
            }
            return;
        };
        let mut edit = GradeEdit {
            path,
            time: clip.place.clip_time(at),
            s: &mut s,
            cx,
        };
        match self.kind {
            Kind::Wheels => wheels(ui, &mut edit),
            Kind::Curves => curve(ui, &mut edit, &mut self.channel),
            _ => {}
        }
    }
}

fn nodes_ui(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    s: &mut EditSession,
    clip: &Clip,
    nodes: &[PrimPath],
    chosen: Option<&PrimPath>,
) {
    let rect = ui.max_rect();
    let body = skin::title(ui, rect, "Nodes");
    let row = Rect::from_min_max(
        pos2(rect.left() + 66., rect.top() + 3.),
        pos2(rect.right(), body.top()),
    );
    let mut bar = skin::child(ui, row, "nodes.actions");
    bar.horizontal(|ui| {
        if ui.button(format!("+ {}", tr("Add node"))).clicked() {
            add(cx, &clip.path);
        }
        if let Some(node) = chosen
            && let Some(index) = nodes.iter().position(|p| p == node)
        {
            let on = enabled(cx.stage, node);
            if ui
                .button(tr(if on { "Bypass" } else { "Enable node" }))
                .clicked()
            {
                cx.invoke_with(
                    "effect.set_enabled",
                    json!({"effects":[node],"enabled":!on}),
                );
            }
            for (name, arrow, to) in [
                ("Move earlier", "←", index.checked_sub(1)),
                (
                    "Move later",
                    "→",
                    (index + 1 < nodes.len()).then_some(index + 1),
                ),
            ] {
                if ui
                    .add_enabled(to.is_some(), egui::Button::new(arrow))
                    .on_hover_text(tr(name))
                    .clicked()
                {
                    cx.invoke_with("effect.reorder", json!({"effects":[node],"index":to}));
                }
            }
            if ui.button("×").on_hover_text(tr("Remove node")).clicked() {
                cx.invoke_with("effect.remove", json!({"effects":[node]}));
            }
        }
    });
    let large = body;
    let ui = &mut skin::child(ui, body, "nodes.graph");
    ui.painter().rect_filled(large, 0., skin::PANEL);
    for x in 0..(large.width() / 18.) as i32 {
        for y in 0..(large.height() / 18.) as i32 {
            ui.painter().circle_filled(
                large.min + vec2(x as f32 * 18. + 9., y as f32 * 18. + 9.),
                0.8,
                Color32::from_gray(67),
            );
        }
    }
    egui::ScrollArea::horizontal().show(ui, |ui| {
        let (space, _) = ui.allocate_exact_size(
            vec2(
                large.width().max(nodes.len() as f32 * 128. + 44.),
                large.height().max(95.),
            ),
            Sense::hover(),
        );
        let y = space.center().y;
        let p = ui.painter();
        p.line_segment(
            [pos2(space.left() + 9., y), pos2(space.right() - 9., y)],
            Stroke::new(1.5, Color32::from_gray(142)),
        );
        for x in [space.left() + 10., space.right() - 10.] {
            p.circle_filled(pos2(x, y), 4.5, Color32::from_rgb(98, 180, 132));
        }
        let left = space.center().x - 64. * nodes.len() as f32 + 14.;
        for (i, node) in nodes.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(left + i as f32 * 128., y - 38.), vec2(100., 76.));
            let hit = ui.interact(rect, ui.id().with(node), Sense::click());
            if hit.clicked() {
                s.effects = vec![node.clone()];
            }
            let selected = chosen == Some(node);
            let name = if is_grade(cx.stage, node) {
                "Lumetri".into()
            } else {
                crate::name_of(cx.stage, node)
            };
            let on = enabled(cx.stage, node);
            p.rect_filled(rect, 4., Color32::from_gray(43));
            if let Some((id, _)) = program(ui) {
                let photo = Rect::from_min_size(rect.min + vec2(4., 4.), vec2(92., 51.));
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
                4.,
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
                pos2(rect.center().x, rect.bottom() - 11.),
                egui::Align2::CENTER_CENTER,
                format!("{:02}  {}", i + 1, name),
                egui::FontId::proportional(11.),
                if on { Color32::WHITE } else { Color32::GRAY },
            );
            for x in [rect.left(), rect.right()] {
                p.circle_filled(pos2(x, y), 3., CYAN);
            }
        }
    });
}
fn enabled(stage: &Stage, node: &PrimPath) -> bool {
    stage
        .prim(node)
        .and_then(|v| v.value("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

impl Grade {
    fn strip(
        &mut self,
        ui: &mut Ui,
        cx: &mut PanelContext<'_>,
        s: &mut EditSession,
        all: &[Clip],
        selected: Option<&Clip>,
    ) {
        let r = ui.max_rect();
        let (content, toolbar) = r.split_top_bottom_at_y((r.bottom() - 34.).max(r.top()));
        let (clips, tracks) =
            content.split_top_bottom_at_y(content.top() + content.height() * 0.665);
        let p = ui.painter();
        p.rect_filled(clips, 0., skin::BAR);
        p.rect_filled(tracks, 0., skin::DARK);
        p.rect_filled(toolbar, 0., skin::DARK);
        let Some(t) = s.timeline().cloned() else {
            return;
        };
        let mut inner = skin::child(ui, clips.shrink(5.), "clip-list");
        egui::ScrollArea::horizontal().show(&mut inner, |ui| {
            ui.horizontal(|ui| {
                for (i, c) in all.iter().enumerate() {
                    let Some(source) = &c.source else {
                        continue;
                    };
                    let h = (clips.height() - 51.).clamp(25., 85.);
                    let (r, hit) = ui.allocate_exact_size(vec2(h * 1.78, h + 39.), Sense::click());
                    let track = t
                        .clips()
                        .find(|(_, clip)| clip.path == c.path)
                        .map(|(index, _)| t.tracks[index].info.number)
                        .unwrap_or(1);
                    let name = crate::name_of(cx.stage, source);
                    let active = selected.is_some_and(|p| p.path == c.path);
                    if hit.on_hover_text(&name).clicked() {
                        s.select(&c.path, false, true);
                        s.go_to(c.place.start());
                    }
                    let img =
                        Rect::from_min_size(r.min + vec2(0., 18.), vec2(r.width(), h)).shrink(1.);
                    let p = ui.painter();
                    let id = if c.place.contains(s.playhead()) {
                        program(ui).map(|p| p.0)
                    } else {
                        None
                    }
                    .or_else(|| {
                        self.pictures
                            .of(
                                ui.ctx(),
                                (cx.stage, cx.resources),
                                source,
                                c.place.clip_time(c.place.start()),
                            )
                            .map(|t| t.id())
                    });
                    if let Some(id) = id {
                        p.image(id, img, UV, C::WHITE);
                    }
                    p.rect_stroke(
                        img,
                        1.,
                        Stroke::new(
                            if active { 2. } else { 1. },
                            if active { skin::RED } else { skin::MUTED },
                        ),
                        StrokeKind::Inside,
                    );
                    skin::label(
                        ui,
                        r.min + vec2(3., 7.),
                        Align2::LEFT_CENTER,
                        format!("{:02}   V{track}", i + 1),
                        11.,
                        skin::TEXT,
                    );
                    skin::label(
                        ui,
                        r.right_top() + vec2(-3., 7.),
                        Align2::RIGHT_CENTER,
                        crate::timecode::timecode(t.sequence.frame_rate, c.place.start()),
                        10.,
                        skin::MUTED,
                    );
                    let codec = cx
                        .stage
                        .prim(source)
                        .and_then(|v| v.value("codec").and_then(Value::as_str).map(str::to_owned))
                        .unwrap_or_else(|| {
                            if bae_motion::query::comps(cx.stage).contains(source) {
                                tr("Composition").to_owned()
                            } else {
                                name
                            }
                        });
                    skin::center(ui, r.with_min_y(img.bottom()), codec, 11., skin::MUTED);
                }
            });
        });
        let p = ui.painter();
        if tracks.height() > 20. {
            let bar = tracks.shrink2(vec2(8., 4.));
            let duration = t.duration().0.max(1);
            let x =
                |t: Time| bar.left() + bar.width() * (t.0 as f32 / duration as f32).clamp(0., 1.);
            for i in 0..=96 {
                let at = bar.left() + bar.width() * i as f32 / 96.;
                p.vline(
                    at,
                    bar.top()..=bar.top() + if i % 8 == 0 { 7. } else { 3. },
                    Stroke::new(1., C::from_gray(102)),
                );
            }
            let video: Vec<_> = t
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.info.kind == TrackKind::Video)
                .map(|(n, _)| n)
                .collect();
            let height = ((bar.height() - 10.) / video.len().max(1) as f32).min(18.);
            for (index, c) in t.clips() {
                if let Some(n) = video.iter().position(|v| *v == index) {
                    let y = bar.bottom() - (n + 1) as f32 * height;
                    let b = Rect::from_min_max(
                        pos2(x(c.place.start()), y),
                        pos2(x(c.place.end()), y + height - 1.),
                    );
                    p.rect_filled(
                        b,
                        1.,
                        if selected.is_some_and(|u| u.path == c.path) {
                            C::from_rgb(73, 121, 147)
                        } else {
                            C::from_rgb(71, 78, 89)
                        },
                    );
                }
            }
            let cursor = x(s.playhead());
            p.vline(cursor, bar.y_range(), Stroke::new(1.2, skin::RED));
            p.rect_filled(
                Rect::from_center_size(pos2(cursor, bar.top() + 2.), vec2(8., 5.)),
                1.,
                skin::RED,
            );
            let hit = ui.interact(bar, ui.id().with("grade.timeline"), Sense::click_and_drag());
            if (hit.clicked() || hit.dragged())
                && let Some(pt) = hit.interact_pointer_pos()
            {
                s.go_to(Time(
                    (((pt.x - bar.left()) / bar.width()).clamp(0., 1.) as f64 * duration as f64)
                        as i64,
                ));
            }
        }
        let w = (toolbar.width() / 20.).min(60.);
        for (n, (key, text)) in [
            ("raw", "Camera Raw"),
            ("tiles", "Color match"),
            ("wheels", "Color wheels"),
            ("hdr", "HDR grade"),
            ("mixer", "RGB Mixer"),
            ("motion", "Motion Effects"),
            ("curve", "Curves"),
            ("slice", "Color slicer"),
            ("warp", "Color warper"),
            ("picker", "Qualifier"),
            ("window", "Window"),
            ("track", "Tracker"),
            ("mask", "Smart mask"),
            ("blur", "Blur"),
            ("key", "Key"),
            ("resize", "Sizing"),
            ("stereo", "Stereo"),
            ("diamond", "Keyframes"),
            ("scope", "Scopes"),
            ("info", "Information"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = if n < 17 {
                toolbar.left() + n as f32 * w
            } else {
                toolbar.right() - (20 - n) as f32 * w
            };
            let b = Rect::from_min_size(pos2(x, toolbar.top() + 2.), vec2(w - 1., 30.));
            let id = match key {
                "wheels" => Some("grade.wheels"),
                "curve" => Some("grade.curves"),
                "scope" => Some("lumetri_scopes"),
                _ => None,
            };
            if skin::button(ui, b, key, text, id.is_some()).clicked() {
                if let Some(id) = id {
                    cx.open_panel(bae_ui::PanelId::new(id));
                } else {
                    cx.notice(tr("Not implemented yet."));
                }
            }
            ui.painter()
                .vline(b.right(), b.y_range(), Stroke::new(1., skin::EDGE));
        }
    }
    fn gallery(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let all = ui.max_rect();
        let body = skin::title(ui, all, "Gallery");
        let (sidebar, grid) = body.split_left_right_at_x(body.left() + body.width() * 0.27);
        let p = ui.painter();
        p.rect_filled(sidebar, 0., skin::DARK);
        let row = Rect::from_min_size(sidebar.min + vec2(0., 6.), vec2(sidebar.width(), 24.));
        p.rect_filled(row, 0., C::from_rgb(63, 64, 69));
        skin::glyph(
            ui,
            row.left_center() + vec2(16., 0.),
            "gallery",
            skin::MUTED,
            0.8,
        );
        skin::label(
            ui,
            row.left_center() + vec2(32., 0.),
            Align2::LEFT_CENTER,
            format!("{}  1", tr("Stills album")),
            11.5,
            skin::TEXT,
        );
        let mut bar = skin::child(
            ui,
            Rect::from_min_size(pos2(all.right() - 117., all.top() + 3.), vec2(112., 20.)),
            "grab",
        );
        let tag = Id::new("grade.still").value();
        if bar
            .button(tr("Grab still"))
            .on_hover_text(tr("Still gallery is session only"))
            .clicked()
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(tag)));
        }
        if let Some((_, rect)) = program(ui) {
            let shot = ui.input(|i| {
                i.raw.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot {
                        user_data, image, ..
                    } if user_data.data.as_ref()?.downcast_ref::<u64>() == Some(&tag) => {
                        Some(image.clone())
                    }
                    _ => None,
                })
            });
            if let Some(image) = shot {
                let p = ui.ctx().pixels_per_point();
                let [w, h] = image.size;
                let x = (rect.left() * p) as usize;
                let y = (rect.top() * p) as usize;
                let x1 = ((rect.right() * p) as usize).min(w);
                let y1 = ((rect.bottom() * p) as usize).min(h);
                if x < x1 && y < y1 {
                    let data = (y..y1)
                        .flat_map(|j| image.pixels[j * w + x..j * w + x1].iter().copied())
                        .collect();
                    let pic = egui::ColorImage::new([x1 - x, y1 - y], data);
                    self.stills
                        .push(ui.ctx().load_texture("still", pic, Default::default()));
                }
            }
        }
        let mut inner = skin::child(ui, grid.shrink(8.), "gallery");
        egui::ScrollArea::vertical().show(&mut inner, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, still) in self.stills.iter().enumerate().rev() {
                    let size =
                        still.size_vec2() * (ui.max_rect().width().min(138.) / still.size_vec2().x);
                    ui.vertical(|ui| {
                        ui.image((still.id(), size));
                        ui.label(format!("1.{:02}", i + 1));
                    });
                }
            });
        });
        if skin::button(
            ui,
            Rect::from_center_size(pos2(all.right() - 17., all.top() + 12.), vec2(25., 22.)),
            "dots",
            "More",
            false,
        )
        .clicked()
        {
            cx.notice(tr("Not implemented yet."));
        }
    }
}
struct GradeEdit<'a, 'b> {
    path: PrimPath,
    time: Time,
    s: &'a mut EditSession,
    cx: &'a mut PanelContext<'b>,
}
impl GradeEdit<'_, '_> {
    fn get(&self, id: u32) -> Option<Value> {
        let attr = param_attr(id);
        self.s
            .scrub
            .as_ref()
            .and_then(|p| p.value_for(&self.path, &attr))
            .cloned()
            .or_else(|| self.cx.stage.prim(&self.path)?.value(&attr).cloned())
    }
    fn put(&mut self, id: u32, value: Value, commit: bool) {
        let attr = param_attr(id);
        if commit {
            self.cx.invoke_with(
                "attr.set_at",
                json!({"path":self.path,"attr":attr,"time":self.time,"value":value}),
            );
        }
        self.s.scrub = Some(Scrub {
            auto_key: false,
            path: self.path.clone(),
            attr,
            value,
            time: self.time,
            peers: Vec::new(),
            committed: commit.then(|| (self.cx.stage.revision(), std::time::Instant::now())),
        });
    }
}
fn rgb(h: f32) -> [f32; 3] {
    [0., -std::f32::consts::TAU / 3., std::f32::consts::TAU / 3.].map(|d| 0.5 + 0.5 * (h + d).cos())
}
fn wheels(ui: &mut Ui, e: &mut GradeEdit<'_, '_>) {
    let size = (ui.available_width() / 3. - 12.)
        .min(ui.available_height() - 76.)
        .clamp(48., 154.);
    ui.columns(3, |columns| {
        for (n, title) in ["Shadows", "Midtones", "Highlights"].iter().enumerate() {
            let ui = &mut columns[n];
            ui.vertical_centered(|ui| {
                ui.label(tr(title));
                let (r, hit) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
                let center = r.center();
                let radius = size * 0.46;
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(center, Color32::from_gray(100));
                for k in 0..=96 {
                    let h = k as f32 * std::f32::consts::TAU / 96.;
                    let [a, b, c] = rgb(h).map(|v| (v * 226. + 18.) as u8);
                    mesh.colored_vertex(
                        center + vec2(h.cos(), h.sin()) * radius,
                        Color32::from_rgb(a, b, c),
                    );
                    if k > 0 {
                        mesh.add_triangle(0, k, k + 1);
                    }
                }
                ui.painter().add(egui::Shape::mesh(mesh));
                let id = 1003 + n as u32;
                let [red, green, blue, _] = match e.get(id) {
                    Some(Value::Color(v)) => v,
                    _ => [0.5, 0.5, 0.5, 1.],
                };
                let offset = vec2(
                    ((2. * red - green - blue) / 1.5) as f32,
                    ((green - blue) / 0.8660254) as f32,
                );
                ui.painter().circle_stroke(
                    center + offset * radius,
                    4.,
                    Stroke::new(1.8, Color32::WHITE),
                );
                if hit.double_clicked() {
                    e.put(id, Value::Color([0.5, 0.5, 0.5, 1.]), true);
                } else if (hit.dragged() || hit.drag_stopped() || hit.clicked())
                    && let Some(pos) = hit.interact_pointer_pos()
                {
                    let d = (pos - center) / radius;
                    let [a, b, c] = rgb(d.y.atan2(d.x))
                        .map(|v| f64::from(0.5 + (v - 0.5) * d.length().min(1.)));
                    e.put(id, Value::Color([a, b, c, 1.]), !hit.dragged());
                }
            });
        }
    });
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        for (id, name, min, max, base) in [
            (11, "Exposure", -5., 5., 0.),
            (12, "Contrast", -100., 100., 0.),
            (20, "Saturation", 0., 200., 100.),
        ] {
            let mut v = e.get(id).and_then(|v| v.as_f64()).unwrap_or(base);
            ui.label(tr(name));
            let response = ui.add(
                egui::DragValue::new(&mut v)
                    .range(min..=max)
                    .speed(if id == 11 { 0.02 } else { 0.5 })
                    .fixed_decimals(2),
            );
            if response.changed() || response.drag_stopped() {
                e.put(id, Value::Float(v), !response.dragged());
            }
        }
    });
}

fn curve(ui: &mut Ui, e: &mut GradeEdit<'_, '_>, channel: &mut usize) {
    let colors = [
        Color32::WHITE,
        Color32::LIGHT_RED,
        Color32::LIGHT_GREEN,
        Color32::LIGHT_BLUE,
    ];
    ui.horizontal(|ui| {
        for (i, name) in ["Master", "R", "G", "B"].iter().enumerate() {
            ui.selectable_value(
                channel,
                i,
                egui::RichText::new(tr(name)).color(Color32::WHITE),
            );
        }
        if ui.button(tr("Reset")).clicked() {
            let old = e.get(39);
            e.put(
                39,
                bae_effects::lumetri_rgb_with(old.as_ref(), *channel, &[]),
                true,
            );
        }
    });
    let old = e.get(39);
    let mut points = bae_effects::lumetri_rgb_points(old.as_ref(), *channel);
    if points.len() < 2 {
        points = vec![[0., 0.], [1., 1.]];
    }
    let (outer, hit) = ui.allocate_exact_size(
        ui.available_size().max(vec2(50., 50.)),
        Sense::click_and_drag(),
    );
    let r = outer.shrink(8.);
    let pos = |[x, y]: [f64; 2]| {
        pos2(
            r.left() + x as f32 * r.width(),
            r.bottom() - y as f32 * r.height(),
        )
    };
    let p = ui.painter();
    p.rect_filled(r, 0., Color32::from_gray(21));
    for i in 0..=4 {
        let v = f64::from(i) / 4.;
        p.line_segment([pos([0., v]), pos([1., v])], LINE);
        p.line_segment([pos([v, 0.]), pos([v, 1.])], LINE);
    }
    let samples = bae_effects::lumetri_rgb_samples(&points);
    let line = samples
        .iter()
        .enumerate()
        .map(|(x, y)| pos([x as f64 / 255., *y]))
        .collect();
    p.add(egui::Shape::line(line, Stroke::new(1.6, colors[*channel])));
    for pt in &points {
        p.circle_filled(pos(*pt), 3.5, colors[*channel]);
    }
    if (hit.dragged() || hit.drag_stopped() || hit.clicked())
        && let Some(mouse) = hit.interact_pointer_pos()
    {
        let x = f64::from(((mouse.x - r.left()) / r.width()).clamp(0.01, 0.99));
        let y = f64::from(((r.bottom() - mouse.y) / r.height()).clamp(0., 1.));
        let drag = hit.id.with("curve.point");
        let index = ui
            .ctx()
            .data_mut(|d| {
                if hit.drag_started() || hit.clicked() {
                    d.remove::<usize>(drag);
                }
                *d.get_temp_mut_or_insert_with(drag, || {
                    if let Some(i) = points.iter().position(|v| (pos(*v) - mouse).length() < 10.) {
                        i
                    } else {
                        let i = points.partition_point(|v| v[0] < x);
                        points.insert(i, [x, y]);
                        i
                    }
                })
            })
            .min(points.len() - 1);
        if index > 0 && index + 1 < points.len() {
            points[index][0] = x.clamp(points[index - 1][0], points[index + 1][0]);
        }
        points[index][1] = y;
        e.put(
            39,
            bae_effects::lumetri_rgb_with(old.as_ref(), *channel, &points),
            !hit.dragged(),
        );
    }
}
