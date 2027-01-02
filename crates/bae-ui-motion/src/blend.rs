//! The scene view is a camera on the motion session. Objects are ordinary layers.
use crate::{Tool, common, session::Pending, tools, viewer::view3d::View3d};
use bae_app::{AppBuilder, Resources};
use bae_model::{LayerKind, PrimPath, Time, Value};
use bae_motion::query;
use bae_ui::{Actions, Invocation, Panel, PanelContext, PanelKind, tr};
use egui::{Context, Id, Key, Ui};
use serde_json::json;
use std::path::{Path, PathBuf};

pub(crate) fn register(app: &mut AppBuilder) {
    bae_ui::i18n::register(&[
        ("New Scene", "新建场景"),
        ("Scene", "场景"),
        ("Cube", "方块"),
        ("Sphere", "球"),
        ("Plane", "平面"),
        ("Add object", "添加物体"),
        ("Orbit view", "环绕"),
        ("Pan view", "平移"),
        ("Dolly view", "推拉"),
        ("Scene view", "场景视图"),
        ("Object mode", "物体模式"),
        ("Mesh parameters", "网格参数"),
        ("Select an object", "请选择一个物体"),
        ("Lock axis", "锁定轴"),
        ("Import model", "导入模型"),
        ("Could not import model.", "模型导入失败。"),
        (
            "Install Blender to open .blend files.",
            "打开 .blend 需要先安装 Blender。",
        ),
        ("Converting in Blender…", "正在使用 Blender 转换…"),
        (
            "Blender could not export the scene.",
            "Blender 无法导出场景。",
        ),
        ("Light object", "灯光"),
        ("Base color", "材质颜色"),
        ("Transform handles", "变换手柄"),
    ]);
    crate::register_panel(
        app,
        "blend.objects",
        PanelKind::new("Scene objects", |_| Box::new(Objects)),
    );
    crate::register_panel(
        app,
        "blend.properties",
        PanelKind::new("Object properties", |_| Box::<Properties>::default()),
    );
}

fn padded(ui: &mut Ui) -> Ui {
    let inner = ui.max_rect().shrink2(egui::vec2(8., 6.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    child.style_mut().visuals.selection.stroke.color = egui::Color32::WHITE;
    child
}
fn bright(text: impl Into<String>, active: bool) -> egui::RichText {
    let name = egui::RichText::new(text);
    if active {
        name.color(egui::Color32::WHITE).strong()
    } else {
        name
    }
}

struct Objects;
#[derive(Default)]
struct Properties {
    eval: common::EvalCache,
}

fn new_scene(cx: &mut PanelContext<'_>) {
    let session = common::session(cx.resources);
    session.lock().expect(Pending::NewComps {
        before: query::comps(cx.stage),
        queue: false,
    });
    cx.invoke_with(
        "comp.create",
        json!({"name":tr("Scene"),"width":1920,"height":1080}),
    );
}

impl Panel for Objects {
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let ui = &mut padded(ui);
        let session = common::session(cx.resources);
        let (comp, selected) = {
            let mut s = session.lock();
            s.sync(cx.stage);
            (s.active_comp.clone(), s.selected_layers.clone())
        };
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("New Scene")).clicked() {
                new_scene(cx);
            }
            if ui.button(tr("Import model")).clicked() {
                cx.invoke(bae_ui::action::ids::OPEN_PROJECT);
            }
        });
        let Some(comp) = comp else {
            return;
        };
        let tools = tools::shared(cx.resources);
        ui.separator();
        ui.strong(tr("Scene view"));
        ui.horizontal_wrapped(|ui| {
            for (name, tool) in [
                ("Select", Tool::Selection),
                ("Orbit view", Tool::OrbitScene),
                ("Pan view", Tool::PanCursor),
                ("Dolly view", Tool::DollyCursor),
            ] {
                if ui
                    .selectable_label(
                        tools.current() == tool,
                        bright(tr(name), tools.current() == tool),
                    )
                    .clicked()
                {
                    tools.lock().set(tool);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (name, mode) in [
                ("Position", tools::GizmoMode::Position),
                ("Rotation", tools::GizmoMode::Rotation),
                ("Scale", tools::GizmoMode::Scale),
                ("Universal", tools::GizmoMode::Universal),
            ] {
                if ui.button(tr(name)).clicked() {
                    let mut t = tools.lock();
                    t.set(Tool::Selection);
                    t.options.gizmo = mode;
                }
            }
        });
        ui.separator();
        ui.strong(tr("Add object"));
        ui.horizontal_wrapped(|ui| {
            for (name, shape) in [("Cube", "cube"), ("Sphere", "sphere"), ("Plane", "plane")] {
                if ui.button(format!("+ {}", tr(name))).clicked() {
                    tools.lock().set(Tool::Selection);
                    crate::actions::new_mesh(cx, &session, shape);
                }
            }
            for (name, kind) in [
                ("Light object", LayerKind::Light),
                ("Camera", LayerKind::Camera),
                ("Text", LayerKind::Text),
            ] {
                if ui.button(format!("+ {}", tr(name))).clicked() {
                    common::new_layer(cx, &session, kind, json!({}));
                }
            }
        });
        ui.separator();
        ui.strong(query::display_name_of(cx.stage, &comp));
        egui::ScrollArea::vertical().show(ui, |ui| {
            for layer in query::comp_layers(cx.stage, &comp) {
                let on = selected.contains(&layer);
                let name = query::display_name_of(cx.stage, &layer);
                let mark = if common::is_3d(cx.stage, &layer) {
                    "◇"
                } else {
                    "–"
                };
                if ui
                    .selectable_label(on, bright(format!(" {mark}  {name}"), on))
                    .clicked()
                {
                    let mut s = session.lock();
                    if !ui.input(|i| i.modifiers.shift) {
                        s.selected_layers.clear();
                    }
                    if s.selected_layers.contains(&layer) {
                        s.selected_layers.retain(|p| p != &layer);
                    } else {
                        s.selected_layers.push(layer);
                    }
                    s.selected_props.clear();
                    s.selected_effects.clear();
                    s.selected_keys.clear();
                }
            }
        });
    }
}

impl Panel for Properties {
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext<'_>) {
        let ui = &mut padded(ui);
        let session = common::session(cx.resources);
        let (layer, time) = {
            let s = session.lock();
            (s.selected_layers.first().cloned(), s.active_time())
        };
        let Some(layer) = layer else {
            ui.label(tr("Select an object"));
            return;
        };
        ui.strong(query::display_name_of(cx.stage, &layer));
        let editing = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(Id::new("blend.mesh")))
            .unwrap_or_default();
        let mut sections = [
            (
                "Transform",
                &[
                    ("Position", "transform:position"),
                    ("Orientation", "transform:orientation"),
                    ("X Rotation", "transform:rotation_x"),
                    ("Y Rotation", "transform:rotation_y"),
                    ("Z Rotation", "transform:rotation"),
                    ("Scale", "transform:scale"),
                    ("Opacity", "transform:opacity"),
                ][..],
            ),
            (
                "Material Options",
                &[
                    ("Base color", "mesh:base_color"),
                    ("Ambient", "material:ambient"),
                    ("Diffuse", "material:diffuse"),
                    ("Specular Intensity", "material:specular_intensity"),
                    ("Specular Shininess", "material:specular_shininess"),
                    ("Metal", "material:metal"),
                ][..],
            ),
            (
                "Mesh parameters",
                &[
                    ("Width", "mesh:width"),
                    ("Height", "mesh:height"),
                    ("Depth", "mesh:depth"),
                    ("Radius", "mesh:radius"),
                ][..],
            ),
        ];
        if editing {
            sections.rotate_right(1);
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (section, fields) in sections {
                if section == "Mesh parameters"
                    && query::layer_kind(cx.stage, &layer).as_deref() != Some("mesh")
                {
                    continue;
                }
                ui.separator();
                ui.strong(tr(section));
                for &(name, attr) in fields {
                    let mesh = query::layer_kind(cx.stage, &layer).as_deref() == Some("mesh");
                    if attr.starts_with("mesh:") && !mesh {
                        continue;
                    }
                    let preview = session
                        .lock()
                        .scrub
                        .as_ref()
                        .and_then(|s| s.value_for(&layer, attr))
                        .cloned();
                    let Some(value) = preview
                        .or_else(|| {
                            common::current_value(
                                self.eval.get(cx.stage),
                                cx.stage,
                                &layer,
                                attr,
                                time,
                            )
                        })
                        .or_else(|| default_value(attr))
                    else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        ui.set_min_height(20.);
                        ui.spacing_mut().item_spacing.x = 3.;
                        ui.add_sized([72., 18.], egui::Label::new(tr(name)).truncate());
                        let edit = if let Value::Vec3(values) = value {
                            xyz(ui, attr, values)
                        } else {
                            common::value_editor(
                                ui,
                                ui.id().with((&layer, attr)),
                                attr,
                                &value,
                                3,
                                tr(name),
                                false,
                                common::value_range(cx.stage, &layer, attr),
                            )
                        };
                        common::apply_edit(cx, &session, &layer, attr, time, edit);
                    });
                }
            }
        });
    }
}

fn xyz(ui: &mut Ui, attr: &str, mut values: [f64; 3]) -> common::Edit {
    let width = ((ui.available_width() - 8.) / 3.).max(40.);
    let mut edit = common::Edit::None;
    for (i, prefix) in ["X ", "Y ", "Z "].into_iter().enumerate() {
        let hit = ui.add_sized(
            [width, 20.],
            egui::DragValue::new(&mut values[i])
                .prefix(prefix)
                .speed(if attr == "transform:position" {
                    1.0
                } else {
                    0.25
                })
                .max_decimals(2),
        );
        if hit.drag_stopped() || hit.changed() {
            let v = Value::Vec3(values);
            edit = if hit.dragged() {
                common::Edit::Live(v)
            } else {
                common::Edit::Commit(v)
            };
        }
    }
    edit
}

fn default_value(attr: &str) -> Option<Value> {
    match attr {
        "mesh:base_color" => Some(Value::Color([0.8, 0.8, 0.8, 1.])),
        "transform:orientation" => Some(Value::Vec3([0.; 3])),
        _ => None,
    }
}

/// Draw the floor in the current camera's projection behind the rendered RGBA image.
/// Y is down in the composition, so its horizontal world plane is X/Z.
pub(crate) fn grid(p: &egui::Painter, view: &crate::render::View, blender: bool) {
    use bae_anim::glam::DVec3;
    use egui::{Color32, Stroke};
    let Some((_, size)) = view.camera else { return };
    let origin = DVec3::new(size.x / 2., size.y / 2., 0.);
    let step = 100.;
    let axis = if blender { 1. } else { 0.58 };
    for k in -32i32..=32 {
        let gray = if k % 5 == 0 {
            if blender { 79 } else { 43 }
        } else if blender {
            62
        } else {
            27
        };
        for (dir, across, color) in [
            (DVec3::X, DVec3::Z, Color32::from_rgb(191, 72, 76)),
            (DVec3::Z, DVec3::X, Color32::from_rgb(77, 160, 91)),
        ] {
            let stroke = if k == 0 {
                Stroke::new(1.3, color.gamma_multiply(axis))
            } else {
                Stroke::new(0.7, Color32::from_gray(gray))
            };
            let base = origin + across * (f64::from(k) * step);
            let mut last = None;
            for a in -16..=16 {
                let next = view
                    .project(base + dir * (f64::from(a) * step * 2.), true)
                    .filter(|v| v.is_finite());
                if let (Some(a), Some(b)) = (last, next) {
                    p.line_segment([a, b], stroke);
                }
                last = next;
            }
        }
    }
}

#[derive(Clone)]
struct Drag {
    layer: PrimPath,
    attr: &'static str,
    base: [f64; 3],
    axis: Option<usize>,
    from: egui::Pos2,
    time: Time,
}
#[derive(Clone, Default)]
struct View {
    saved: Option<(PrimPath, View3d, Tool)>,
    drag: Option<Drag>,
    mesh: bool,
    last: Option<View3d>,
}

/// Before the AE keymap sees letters used for modal transforms.
pub fn viewport(ctx: &Context, cx: &mut PanelContext<'_>, workspace: &str, modal: bool) {
    let id = Id::new("blend.view");
    let mut view = ctx
        .data_mut(|d| d.remove_temp::<View>(id))
        .unwrap_or_default();
    let active = matches!(workspace, "blend" | "blender");
    if !active && view.saved.is_none() && view.drag.is_none() {
        return;
    }
    let session = common::session(cx.resources);
    let tools = tools::shared(cx.resources);
    let (comp, layer, t) = {
        let mut s = session.lock();
        if active {
            s.sync(cx.stage);
        }
        let comp = s.active_comp.clone();
        if let Some((old, was, tool)) = &view.saved
            && (!active || comp.as_ref() != Some(old))
        {
            let current = s.views3d.entry(old.clone()).or_default();
            view.last = Some(current.current);
            current.switch(*was);
            tools.lock().set(*tool);
            view.saved = None;
        }
        if active
            && view.saved.is_none()
            && let Some(p) = &comp
        {
            let current = s.views3d.entry(p.clone()).or_default();
            view.saved = Some((p.clone(), current.current, tools.current()));
            current.switch(view.last.unwrap_or(View3d::Custom(1)));
            tools.lock().set(Tool::Selection);
        }
        (comp, s.selected_layers.first().cloned(), s.active_time())
    };
    let keys = workspace == "blender" && !modal && !ctx.text_edit_focused();
    if !keys && let Some(drag) = view.drag.take() {
        common::apply_edit(
            cx,
            &session,
            &drag.layer,
            drag.attr,
            drag.time,
            common::Edit::Cancel,
        );
    }
    if keys && let Some(comp) = comp {
        let hit = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        for (key, name) in [
            (Key::F26, "active_camera"),
            (Key::F27, "front"),
            (Key::F29, "right"),
            (Key::F31, "custom_1"),
            (Key::F33, "top"),
            (Key::F35, "back"),
        ] {
            if hit(key)
                && let Some(v) = View3d::parse(name)
            {
                session
                    .lock()
                    .views3d
                    .entry(comp.clone())
                    .or_default()
                    .switch(v);
            }
        }
        if hit(Key::Tab) {
            if layer
                .as_ref()
                .and_then(|l| query::layer_kind(cx.stage, l))
                .as_deref()
                == Some("mesh")
            {
                view.mesh = !view.mesh;
            } else {
                notice(cx, "Not implemented yet.");
            }
        }
        let mouse = ctx
            .pointer_hover_pos()
            .unwrap_or_else(|| ctx.content_rect().center());
        if view.drag.is_none() {
            for (key, attr) in [
                (Key::G, "transform:position"),
                (Key::R, "transform:orientation"),
                (Key::S, "transform:scale"),
            ] {
                if !hit(key) {
                    continue;
                }
                if let Some(p) = &layer
                    && let Some(Value::Vec3(base)) = common::current_value(
                        common::EvalCache::default().get(cx.stage),
                        cx.stage,
                        p,
                        attr,
                        t,
                    )
                {
                    view.drag = Some(Drag {
                        layer: p.clone(),
                        attr,
                        base,
                        axis: None,
                        from: mouse,
                        time: t,
                    });
                } else {
                    notice(cx, "Select an object");
                }
            }
        }
        if let Some(d) = &mut view.drag {
            for (axis, key) in [Key::X, Key::Y, Key::Z].into_iter().enumerate() {
                if hit(key) {
                    d.axis = Some(axis);
                }
            }
            let delta = mouse - d.from;
            let by = f64::from(delta.x - delta.y);
            let mut value = d.base;
            match d.attr {
                "transform:position" => {
                    if let Some(axis) = d.axis {
                        value[axis] += by;
                    } else {
                        value[0] += f64::from(delta.x);
                        value[1] += f64::from(delta.y);
                    }
                }
                "transform:scale" => {
                    for (n, v) in value.iter_mut().enumerate() {
                        if d.axis.is_none_or(|a| n == a) {
                            *v *= (1. + by / 180.).max(0.001);
                        }
                    }
                }
                _ => value[d.axis.unwrap_or(2)] += by * 0.5,
            }
            let cancel = hit(Key::Escape) || ctx.input(|i| i.pointer.secondary_clicked());
            let finish = hit(Key::Enter) || ctx.input(|i| i.pointer.primary_clicked());
            let edit = if cancel {
                common::Edit::Cancel
            } else if finish {
                common::Edit::Commit(Value::Vec3(value))
            } else {
                common::Edit::Live(Value::Vec3(value))
            };
            common::apply_edit(cx, &session, &d.layer, d.attr, d.time, edit);
            if cancel || finish {
                view.drag = None;
            } else {
                let axis = d.axis.map_or("XYZ", |n| ["X", "Y", "Z"][n]);
                egui::Area::new(Id::new("blend.hint"))
                    .fixed_pos(mouse + egui::vec2(12., 16.))
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(format!(
                                "{}  {axis}   {:.1}   {:.1}   {:.1}",
                                tr("Lock axis"),
                                value[0],
                                value[1],
                                value[2]
                            ));
                        });
                    });
            }
        }
    }
    ctx.data_mut(|data| {
        data.insert_temp(Id::new("blend.transform"), view.drag.is_some());
        data.insert_temp(Id::new("blend.mesh"), keys && view.mesh);
        data.insert_temp(id, view);
    });
}

fn notice(cx: &mut PanelContext<'_>, text: &str) {
    cx.invoke_with(bae_ui::action::ids::NOTICE, json!({"text":tr(text)}));
}

fn convert(source: &Path, dir: &Path) -> Result<PathBuf, String> {
    let mut candidates = vec![PathBuf::from(
        "/Applications/Blender.app/Contents/MacOS/Blender",
    )];
    if let Some(programs) = std::env::var_os("ProgramFiles") {
        let root = PathBuf::from(programs).join("Blender Foundation");
        if let Ok(versions) = std::fs::read_dir(root) {
            candidates.extend(versions.flatten().map(|d| d.path().join("blender.exe")));
        }
    }
    let blender = candidates
        .into_iter()
        .find(|f| f.is_file())
        .unwrap_or_else(|| PathBuf::from("blender"));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let folder = dir.join("models").join(stamp.to_string());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let out = folder.join("scene.glb");
    let status = std::process::Command::new(blender)
        .args(["--background", "--factory-startup", "--disable-autoexec"])
        .arg(source)
        .args([
            "--python-exit-code",
            "1",
            "--python-expr",
            "import bpy,sys; bpy.ops.export_scene.gltf(filepath=sys.argv[-1],export_format='GLB')",
            "--",
        ])
        .arg(&out)
        .status()
        .map_err(|_| tr("Install Blender to open .blend files.").to_owned())?;
    if status.success() && out.is_file() {
        Ok(out)
    } else {
        Err(tr("Blender could not export the scene.").to_owned())
    }
}

pub fn open(resources: &Resources, path: PathBuf) {
    let Some(actions) = resources.get::<Actions>().cloned() else {
        return;
    };
    let Some(dir) = resources
        .get::<bae_platform::AppDirs>()
        .map(|d| d.data.clone())
    else {
        return;
    };
    let session = common::session(resources);
    let comp = session.lock().active_comp.clone();
    std::thread::spawn(move || {
        let say = |text: &str| {
            actions.send(Invocation::with_params(
                bae_ui::action::ids::NOTICE,
                json!({"text":text}),
            ))
        };
        let file = if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("blend"))
        {
            say(tr("Converting in Blender…"));
            match convert(&path, &dir) {
                Ok(file) => file,
                Err(e) => {
                    say(&e);
                    return;
                }
            }
        } else {
            path
        };
        let probe = bae_import::probe(&[file], &Default::default());
        if probe.files.is_empty() {
            say(tr("Could not import model."));
            return;
        }
        let mut params = json!({"files":probe.files,"create_comp":comp.is_none()});
        if let Some(c) = comp {
            params["comp"] = json!(c);
        }
        actions.send(Invocation::with_params("item.import", params));
    });
}
