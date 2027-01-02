//! The scene view is a camera on the motion session. Objects are ordinary layers.
//! The Blender workspace paints its own chrome; the AE layout keeps the older panels.

mod chrome;
mod cycles;
pub(crate) use cycles::Viewport;
mod input;
mod keys;
mod navigation;
mod selection;
pub(crate) use navigation::navigate;
pub(crate) use selection::select;
pub(crate) fn selects(ctx: &egui::Context) -> bool {
    scene::shelf(ctx) == 0
        || ctx.data(|d| {
            d.get_temp::<bool>(egui::Id::new("blend.mesh"))
                .unwrap_or_default()
        })
}
mod objects;
pub(crate) use objects::isolate;
mod outliner;
mod properties;
mod scene;
mod theme;
mod timeline;
mod units;
mod viewport_ui;
mod widgets;

use crate::{
    Tool,
    common,
    tools,
    viewer::view3d::{View3d, ViewCamera},
};
use bae_app::AppBuilder;
use bae_model::{PrimPath, Time};
use bae_motion::query;
use bae_ui::{PanelContext, tr};
use egui::{Context, Id, Key};
use serde_json::json;
#[path = "../blend_file.rs"]
mod file;
pub use file::open;
pub(crate) use file::reload_source;

pub(crate) use theme::backdrop;
pub(crate) use viewport_ui::{outline, overlay};

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Body paint", "车漆"),
    ("Roof paint", "顶漆"),
    ("New Scene", "新建场景"),
    ("Scene", "场景"),
    ("Sphere", "球"),
    ("Plane", "平面"),
    ("Add object", "添加物体"),
    ("Add Object", "添加"),
    ("Orbit view", "环绕"),
    ("Pan view", "平移"),
    ("Dolly view", "推拉"),
    ("Scene view", "场景视图"),
    ("Edit Mode", "编辑模式"),
    ("Local", "局部"),
    ("Unlinked", "未连接"),
    ("Material slot", "材质槽"),
    ("Base color", "基础色"),
    ("Opacity", "不透明度"),
    ("Hidden", "隐藏"),
    ("Relink to selected object", "改连到选中的物体"),
    ("Edit Mode requires a mesh.", "编辑模式需要选中网格。"),
    ("Object mode", "物体模式"),
    ("Object Mode", "物体模式"),
    ("Mesh parameters", "网格参数"),
    ("Select an object", "请选择一个物体"),
    ("Lock axis", "锁定轴"),
    ("Import model", "导入模型"),
    ("Could not import model.", "模型导入失败。"),
    ("Converting in Blender…", "正在使用 Blender 转换…"),
    (
        "Blender could not export the scene.",
        "Blender 无法导出场景。",
    ),
    ("Light object", "灯光"),
    ("Base color", "材质颜色"),
    ("World color", "世界颜色"),
    ("Light color", "灯光颜色"),
    ("Area light", "面光源"),
    ("Transmission", "透射"),
    ("Metallic", "金属度"),
    ("Roughness", "粗糙度"),
    ("Emission", "自发光"),
    ("Strength", "强度"),
    ("Samples", "采样次数"),
    ("Transparent", "透明背景"),
    ("Transform handles", "变换手柄"),
    ("3D Viewport", "3D 视图"),
    ("Outliner", "大纲视图"),
    ("Properties", "属性"),
    ("User Perspective", "用户透视"),
    ("Camera Perspective", "摄像机透视"),
    ("User Orthographic", "用户正交"),
    ("Front Orthographic", "前视正交"),
    ("Back Orthographic", "后视正交"),
    ("Top Orthographic", "顶视正交"),
    ("Bottom Orthographic", "底视正交"),
    ("Right Orthographic", "右视正交"),
    ("Left Orthographic", "左视正交"),
    ("Scene Collection", "场景集合"),
    ("View Layer", "视图层"),
    ("Transform", "变换"),
    ("Location", "位置"),
    ("Rotation", "旋转"),
    ("Scale", "缩放"),
    ("Overlays", "叠加层"),
    ("Global", "全局"),
    ("Median Point", "中点"),
    ("Snap", "吸附"),
    ("Proportional Editing", "衰减编辑"),
    ("Perspective", "透视"),
    ("Search", "搜索"),
    ("File", "文件"),
    ("Edit", "编辑"),
    ("Render", "渲染"),
    ("Rendered · Cycles", "渲染 · Cycles"),
    ("samples", "次采样"),
    (
        "Install the optional Cycles component to render this view.",
        "请安装可选的 Cycles 组件来渲染当前视图。",
    ),
    ("Download / installed size", "下载大小 / 安装大小"),
    (
        "Preview builds use the component next to the application.",
        "预览版使用程序旁的配套组件，请将组件放到下列目录。",
    ),
    ("Download Cycles", "下载 Cycles"),
    (
        "Cycles unavailable. Showing real-time view.",
        "Cycles 无法启动，正在显示实时画面。",
    ),
    ("Window", "窗口"),
    ("Help", "帮助"),
    ("View", "视图"),
    ("Select", "选择"),
    ("Options", "选项"),
    ("Object", "物体"),
    ("Output", "输出"),
    ("World", "世界"),
    ("Modifiers", "修改器"),
    ("Material", "材质"),
    ("Not implemented yet.", "还没做。"),
    ("Layout", "布局"),
    ("Sculpting", "雕刻"),
    ("Texture Paint", "纹理绘制"),
    ("Shading", "着色"),
    ("Animation", "动画"),
    ("Compositing workspace", "合成"),
    ("Geometry Nodes", "几何节点"),
    ("Scripting", "脚本"),
    ("Open", "打开"),
    ("Switch", "切换"),
    ("Save As", "另存"),
    ("Open Project", "打开工程"),
    ("Left mouse: select", "左键：选择"),
    ("Middle mouse: orbit", "中键：环绕"),
    ("Shift middle mouse: pan", "Shift 中键：平移"),
    ("Wheel: zoom", "滚轮：缩放"),
];

/// Blender's own glossary, even when a later table reused the English word.
pub(crate) fn text(en: &str) -> String {
    if bae_ui::i18n::lang() == bae_ui::i18n::Lang::Zh
        && let Some((_, zh)) = ZH.iter().find(|(key, _)| *key == en)
    {
        return (*zh).to_owned();
    }
    tr(en).to_owned()
}

pub(crate) fn register(app: &mut AppBuilder) {
    file::register(app);
    bae_ui::i18n::register(ZH);
    bae_ui::i18n::register(bae_ui_panels::cycles::ZH);
    crate::register_panel(app, "blend.objects", outliner::kind());
    crate::register_panel(app, "blend.properties", properties::kind());
}

pub(crate) fn note_region(ctx: &Context, name: &str, rect: egui::Rect) {
    ctx.data_mut(|d| {
        let mut map = d
            .get_temp::<Vec<(String, egui::Rect)>>(Id::new("blend.regions"))
            .unwrap_or_default();
        if let Some(slot) = map.iter_mut().find(|(n, _)| n == name) {
            slot.1 = rect;
        } else {
            map.push((name.to_owned(), rect));
        }
        d.insert_temp(Id::new("blend.regions"), map);
    });
}

/// Draw the floor in the current camera's projection. Y is down in the
/// composition, so its horizontal world plane is X/Z.
pub(crate) fn grid(p: &egui::Painter, view: &crate::render::View, blender: bool) {
    use bae_anim::glam::DVec3;
    use egui::{Color32, Stroke};
    let Some((camera, size)) = view.camera else { return };
    let origin = DVec3::new(size.x / 2., size.y / 2., 0.);
    let step = 100.;
    if !blender {
        for k in -32i32..=32 {
            let gray = if k % 5 == 0 { 43 } else { 27 };
            for (dir, across, color) in [
                (DVec3::X, DVec3::Z, theme::AXIS_X),
                (DVec3::Z, DVec3::X, theme::AXIS_Y),
            ] {
                let stroke = if k == 0 {
                    Stroke::new(1.3, color.gamma_multiply(0.58))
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
        return;
    }
    let eye = camera.position();
    // Floor axes as sampled on the factory screenshot. Theme axis colors stay
    // saturated for the number cells.
    let floor_x = Color32::from_rgb(186, 57, 69);
    let floor_y = Color32::from_rgb(120, 169, 56);
    for k in -48i32..=48 {
        let major = k % 5 == 0;
        for (dir, across, axis_color) in [
            (DVec3::X, DVec3::Z, floor_x),
            (DVec3::Z, DVec3::X, floor_y),
        ] {
            let base = origin + across * (f64::from(k) * step);
            let mut last = None;
            let mut last_world: Option<DVec3> = None;
            for a in -24..=24 {
                let world = base + dir * (f64::from(a) * step * 2.);
                let next = view.project(world, true).filter(|v| v.is_finite());
                if let (Some(a_pt), Some(b_pt), Some(prev)) = (last, next, last_world) {
                    let mid: DVec3 = (prev + world) * 0.5;
                    let metres = (mid - eye).length() / 100.0;
                    // Solid across the working floor, gone only toward the horizon.
                    let fade = (1.0_f64 - (metres - 20.0) / 36.0).clamp(0.0, 1.0) as f32;
                    if fade > 0.04 {
                        let stroke = if k == 0 {
                            Stroke::new(1.0, with_fade(axis_color, fade))
                        } else {
                            let color = if major { theme::GRID } else { theme::GRID_SOFT };
                            Stroke::new(if major { 1.0 } else { 0.75 }, with_fade(color, fade))
                        };
                        p.line_segment([a_pt, b_pt], stroke);
                    }
                }
                last = next;
                last_world = Some(world);
            }
        }
    }
}

fn with_fade(color: egui::Color32, fade: f32) -> egui::Color32 {
    let [r, g, b, _] = color.to_array();
    egui::Color32::from_rgba_unmultiplied(r, g, b, (fade.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[derive(Clone, Default)]
struct View {
    saved: Option<(PrimPath, View3d, Tool)>,
    drag: Option<keys::Drag>,
    mesh: Option<PrimPath>,
    cancelling: bool,
}

/// Before the AE keymap sees letters used for modal transforms.
pub fn viewport(ctx: &Context, cx: &mut PanelContext<'_>, workspace: &str, modal: bool) {
    let revision = cx.stage.revision();
    let loaded = ctx.data_mut(|d| {
        let id = Id::new("blend.stage");
        let before = d.get_temp::<u64>(id);
        d.insert_temp(id, revision);
        before.is_none_or(|old| old != revision && cx.stage.changes_since(old).is_none())
    });
    if loaded
        && bae_anim::model_objects::LEGACY
            .iter()
            .any(|(attr, _)| !cx.stage.prims_with(attr).is_empty())
    {
        cx.invoke_with("model.migrate_paint", serde_json::json!({}));
    }
    let blender = workspace == "blender";
    theme::sync(ctx, blender);
    ctx.data_mut(|d| d.insert_temp(Id::new("blend.nav"), blender));
    if blender {
        scene::seed(ctx, cx);
    } else {
        scene::restore(ctx, cx);
    }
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
            current.switch(*was);
            tools.lock().set(*tool);
            view.saved = None;
            view.mesh = None;
            navigation::reset(ctx);
        }
        if active
            && view.saved.is_none()
            && let Some(p) = &comp
        {
            let current = s.views3d.entry(p.clone()).or_default();
            view.saved = Some((p.clone(), current.current, tools.current()));
            current.switch(View3d::Active);
            tools.lock().set(Tool::Selection);
        }
        (comp, s.selected_layers.first().cloned(), s.active_time())
    };
    if blender
        && let Some(p) = &comp
    {
        let cam_mark = Id::new(("blend.factory_cam", p.as_str()));
        let ready = ctx.data(|d| d.get_temp::<bool>(cam_mark).unwrap_or(false));
        if !ready
            && let Some(info) = query::comp_info(cx.stage, p)
        {
            let cam = factory_user_camera(info.width, info.height, info.pixel_aspect)
                .camera(View3d::Custom(1));
            ctx.data_mut(|d| {
                d.insert_temp(Id::new("blend.factory_eye"), cam);
                d.insert_temp(cam_mark, true);
            });
        }
    }
    let toggle = ctx
        .data_mut(|d| d.remove_temp::<bool>(Id::new("blend.mode_toggle")))
        .unwrap_or_default();
    let keys = active
        && !modal
        && !ctx.text_edit_focused()
        && (input::hovered(ctx) || view.drag.is_some() || toggle);
    if (!active
        || modal
        || ctx.text_edit_focused()
        || view
            .drag
            .as_ref()
            .is_some_and(|d| Some(&d.layer) != layer.as_ref()))
        && let Some(drag) = view.drag.take()
    {
        drag.cancel(cx, &session);
    }
    if view.mesh.is_some() && view.mesh.as_ref() != layer.as_ref() {
        view.mesh = None;
    }
    let mut consumed = view.drag.is_some();
    if keys && let Some(comp) = comp {
        use input::Action;
        let mut finish = false;
        let mut cancel = false;
        let mut actions = input::actions(ctx, view.drag.is_some());
        if toggle {
            actions.push(Action::Edit);
        }
        for action in actions {
            match action {
                Action::Grab | Action::Rotate | Action::Scale => {
                    if let Some(old) = view.drag.take() {
                        old.cancel(cx, &session);
                    }
                    view.drag = layer
                        .as_ref()
                        .and_then(|path| keys::Drag::begin(ctx, cx.stage, &comp, path, t, action));
                    if view.drag.is_none() {
                        widgets::notice(cx, "Select an object");
                    }
                    consumed = true;
                }
                Action::Cancel => cancel = true,
                Action::Confirm => finish = true,
                Action::Edit => {
                    if view.mesh.is_some() {
                        view.mesh = None;
                    } else if let Some(path) = &layer
                        && query::layer_kind(cx.stage, path).as_deref() == Some("mesh")
                        && !query::is_locked(cx.stage, path)
                    {
                        view.mesh = Some(path.clone());
                        selection::enqueue(ctx, Action::SelectAll);
                    } else {
                        widgets::notice(cx, "Edit Mode requires a mesh.");
                    }
                }
                Action::SelectAll | Action::Deselect | Action::Invert | Action::Box => {
                    selection::enqueue(ctx, action)
                }
                action if view.drag.is_some() => view.drag.as_mut().unwrap().input(action),
                action => navigation::enqueue(ctx, action),
            }
        }
        if let Some(drag) = &view.drag {
            let mouse = ctx
                .pointer_hover_pos()
                .unwrap_or_else(|| ctx.content_rect().center());
            let mods = ctx.input(|i| i.modifiers);
            let value = drag.value(mouse, mods.shift, mods.ctrl || mods.command);
            if cancel {
                drag.cancel(cx, &session);
            } else {
                drag.apply(cx, &session, value, finish);
            }
            if cancel || finish {
                view.drag = None;
            } else {
                let value = drag.display(value);
                ctx.set_cursor_icon(egui::CursorIcon::Move);
                egui::Area::new(Id::new("blend.hint"))
                    .fixed_pos(mouse + egui::vec2(12., 16.))
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(format!(
                                "{} {}  {}    {:.2}   {:.2}   {:.2}",
                                text("Lock axis"),
                                drag.hint(),
                                drag.typed,
                                value[0],
                                value[1],
                                value[2]
                            ));
                        });
                    });
            }
        } else if !consumed && view.mesh.is_none() {
            shortcuts(ctx, cx, &session, &comp, layer.as_ref(), t);
        }
    }
    if blender {
        // Consume viewport keys before a toolbar button can handle Enter.
        chrome::show(ctx, cx);
        timeline::show(ctx, cx);
    }
    let secondary = ctx.input(|i| (i.pointer.secondary_pressed(), i.pointer.secondary_down()));
    let suppress_menu = view.cancelling || (consumed && secondary.0);
    view.cancelling = suppress_menu && secondary.1;
    ctx.data_mut(|data| {
        data.insert_temp(Id::new("blend.cancel_menu"), active && suppress_menu);
        data.insert_temp(Id::new("blend.transform"), view.drag.is_some());
        data.insert_temp(Id::new("blend.block_click"), consumed);
        data.insert_temp(Id::new("blend.mesh"), active && view.mesh.is_some());
        data.insert_temp(id, view);
    });
}

/// Factory user perspective. Eye offset is in Blender metres (X, Y, Z up),
/// placed where Y is down and Z is depth. Lens is the comp's default 50 mm.
fn factory_user_camera(width: u32, height: u32, par: f64) -> ViewCamera {
    use bae_anim::glam::DVec3;
    let ppm = units::DEFAULT_PPM;
    let centre = DVec3::new(f64::from(width) / 2.0, f64::from(height) / 2.0, 0.0);
    // Mostly the +X side, 16° toward the front, 22° above the floor, 33 m out.
    // Far enough that the factory camera clears the tool shelf once the comp fills the view.
    let eye_m = DVec3::new(29.415, -8.43, 12.36);
    let position = DVec3::new(
        centre.x + eye_m.x * ppm,
        centre.y - eye_m.z * ppm,
        eye_m.y * ppm,
    );
    let zoom = bae_anim::default_camera_zoom(width, par);
    ViewCamera::Perspective {
        position,
        target: centre,
        zoom,
    }
}

fn shortcuts(
    ctx: &Context,
    cx: &mut PanelContext<'_>,
    session: &crate::session::SharedSession,
    comp: &PrimPath,
    layer: Option<&PrimPath>,
    t: Time,
) {
    let hit = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    let shift = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, k));
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::H)) {
        objects::visibility(ctx, cx, comp, t, true);
    } else if hit(Key::H) {
        objects::visibility(ctx, cx, comp, t, false);
    }
    if hit(Key::Slash) || hit(Key::F22) {
        objects::toggle_local(ctx, comp);
    }
    if shift(Key::D) {
        if let Some(p) = layer {
            let before = query::comp_layers(cx.stage, comp);
            cx.invoke_with("layer.duplicate", json!({"layers": [p]}));
            session.lock().expect(crate::session::Pending::NewLayers {
                comp: comp.clone(),
                before,
            });
        } else {
            widgets::notice(cx, "Select an object");
        }
    }
    if shift(Key::A) {
        ctx.data_mut(|d| d.insert_temp(Id::new("blend.add"), true));
    }
    if hit(Key::X)
        && let Some(p) = layer
        && objects::Selection::get(ctx).for_layer(p).is_empty()
    {
        cx.invoke_with("layer.delete", json!({"layers": [p], "time": t}));
        session.lock().selected_layers.clear();
    }
    if hit(Key::Space) {
        let mut s = session.lock();
        if s.is_playing() {
            s.stop();
        } else if let Some(info) = query::comp_info(cx.stage, comp) {
            s.play(&info);
        }
    }
    if hit(Key::I) {
        let Some(p) = layer else {
            widgets::notice(cx, "Select an object");
            return;
        };
        if let Some(batch) = ctx
            .data(|d| d.get_temp::<keys::Target>(Id::new(("blend.target", p))))
            .and_then(|target| target.objects)
        {
            batch.keyframe(cx, p, t);
            return;
        }
        let mut edits = Vec::new();
        for attr in [
            "transform:position",
            "transform:orientation",
            "transform:scale",
        ] {
            if let Some(value) = common::current_value(
                common::EvalCache::default().get(cx.stage),
                cx.stage,
                p,
                attr,
                t,
            ) {
                edits.push(json!({"path": p, "attr": attr, "time": t, "value": value}));
            }
        }
        if edits.is_empty() {
            widgets::notice(cx, "Select an object");
        } else {
            cx.invoke_with("attr.set_many", json!({"auto_key": true, "edits": edits}));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exported_colors_and_units() {
        assert_eq!(super::theme::PROPS, egui::Color32::from_rgb(61, 61, 61));
        assert_eq!(super::theme::NUM, egui::Color32::from_rgb(84, 84, 84));
        assert_eq!(super::theme::ORANGE, egui::Color32::from_rgb(232, 146, 68));
        assert_eq!(super::units::DEFAULT_PPM, 100.);
        assert!(
            super::ZH
                .iter()
                .any(|(en, zh)| *en == "Outliner" && *zh == "大纲视图")
        );
        assert!(
            super::ZH
                .iter()
                .any(|(en, zh)| *en == "Properties" && *zh == "属性")
        );
        assert!(
            super::ZH
                .iter()
                .any(|(en, zh)| *en == "Overlays" && *zh == "叠加层")
        );
        assert!(!super::ZH.iter().any(|(en, _)| *en == "Cube"));
    }
}
