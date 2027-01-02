//! The preview keeps the document, history and every craft alive for the lifetime of the window.
mod animation;
pub mod caption;
pub mod input;
pub mod leonardo;
pub(crate) mod photo;
mod switcher;
pub(crate) use switcher::icon as face_icon;
mod toolbar;
pub(super) mod transfer;
pub use transfer::{clear_copy_row, file_target, select_for_copy, target_details};

pub type Prepare = Box<dyn FnOnce() -> Result<serde_json::Value, String> + Send>;
pub struct SourceMonitor(pub Box<dyn Fn(&PrimPath) + Send + Sync>);
use super::*;
use crate::Node;
pub(crate) use animation::Painted;
pub use animation::{Source, canvas, mark};
use bae_model::{PrimPath, Time};
use serde_json::json;
use std::path::{Path, PathBuf};

pub struct Suite {
    pub import: fn(&Resources, PathBuf),
    pub prepare: fn(&Resources, Vec<PathBuf>, serde_json::Value),
    pub reduce_motion: bool,
    pub viewport: fn(&Context, &mut PanelContext<'_>, &str, bool),
}
pub const FACES: [(&str, &str, &str); 6] = [
    ("motion", "BetterEffects", "bae"),
    ("draw", "BetterArtboard", "bai"),
    ("edit", "BetterProduction", "bpr"),
    ("photo", "BetterPhotoStudio", "bps"),
    ("leonardo", "BetterLeonardo", "brp"),
    ("blend", "BetterBlend", "bblend"),
];

// The native app menu and the document title are outside egui. The process
// has one main project window; its identity changes, its data directory never does.
static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn active_face() -> (&'static str, &'static str, &'static str) {
    FACES[ACTIVE.load(std::sync::atomic::Ordering::Relaxed)]
}
pub fn face_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "ai" | "bai" => "draw",
        "psd" | "psb" | "bps" => "photo",
        "prproj" | "bpr" => "edit",
        "brp" | "otio" | "xml" => "leonardo",
        "bblend" | "blend" | "glb" | "gltf" | "fbx" | "obj" => "blend",
        _ => "motion",
    }
}

pub fn install(app: &mut bae_app::AppBuilder, suite: Suite) {
    app.insert_resource(suite);
    crate::i18n::register(&[
        (
            "Drop on a composition, video track or source monitor",
            "请放到合成、视频轨道或源监视器",
        ),
        ("This track cannot accept video", "该轨道不能放视频"),
        ("This layer is locked", "图层已锁定"),
        (
            "This layer has no source to replace",
            "此图层没有可替换的来源",
        ),
        ("This panel cannot accept files", "这个面板不能接收文件"),
        ("No project", "未打开项目"),
        ("Replace layer source", "替换图层来源"),
    ]);
    leonardo::translations();
    crate::i18n::register(&[
        ("Switch application ⌘⌥1–6", "切换到其他软件 ⌘⌥1–6"),
        (
            "Switch application Ctrl+Alt+1–6",
            "切换到其他软件 Ctrl+Alt+1–6",
        ),
        ("Untitled", "未命名"),
        ("Demo", "演示"),
        ("Maximize", "最大化"),
        ("Restore", "还原"),
        ("Essentials", "基本功能"),
        ("Share", "共享"),
        ("Notifications", "通知"),
        ("Search panels", "搜索面板"),
        ("No matching panels", "没有匹配的面板"),
        ("Workspace", "工作区"),
        ("Export", "导出"),
        ("Edit workspace", "编辑"),
        ("Preview 2027-01-03", "预览版 2027-01-03"),
        ("BAI Document", "矢量文档"),
        ("BPS Document", "图像文档"),
        ("Not implemented yet.", "还没做。"),
        (
            "Not implemented yet. Export FCP XML or OTIO.",
            "还没做。请从达芬奇导出 FCP XML 或 OTIO。",
        ),
        ("Photo page", "照片"),
        ("Cut page", "快编"),
        ("Edit page", "剪辑"),
        ("Color page", "调色"),
        ("Deliver", "交付"),
        ("Media page", "媒体"),
        ("AE layout", "像 AE"),
        ("Blender layout", "Blender 界面"),
        ("Layout", "布局"),
        ("Modeling", "建模"),
        ("Sculpting", "雕刻"),
        ("UV Editing", "UV 编辑"),
        ("Shading", "着色方式"),
        ("Texture Paint", "纹理绘制"),
        ("Geometry Nodes", "几何节点"),
        ("Scripting", "脚本"),
        ("Compositing workspace", "合成处理"),
        ("Animation", "动画"),
        ("Rendering", "渲染"),
        ("Compositing", "合成"),
        ("Scene objects", "物体"),
        ("Object properties", "属性"),
        ("Color nodes", "节点"),
        ("Color wheels", "色轮"),
        ("Stills", "静帧库"),
        ("Clips", "片段"),
    ]);
    let tabs = Node::tabs;
    let row = Node::row;
    let col = Node::column;
    let mut add = |id: &str, title: &str, craft: &str, keymap: &str, root| {
        app.register(
            id,
            WorkspacePreset::new(title, keymap, root)
                .craft(craft)
                .order(100),
        )
        .expect("unique suite workspace");
    };
    add(
        "leonardo",
        "BetterLeonardo",
        "edit",
        "pr",
        col(vec![
            (
                55.,
                row(vec![
                    (20., tabs(&["grade.pool", "edit_effects"])),
                    (29., tabs(&["edit_source"])),
                    (29., tabs(&["edit_program"])),
                    (22., tabs(&["edit_effect_controls"])),
                ]),
            ),
            (
                45.,
                row(vec![
                    (94., tabs(&["edit_timeline"])),
                    (6., tabs(&["edit_meters"])),
                ]),
            ),
        ]),
    );
    add(
        "leonardo_color",
        "Color page",
        "edit",
        "pr",
        col(vec![
            (
                393.,
                row(vec![
                    (552., tabs(&["grade.stills", "grade.pool"])),
                    (622., tabs(&["edit_program"])),
                    (552., tabs(&["grade.nodes", "edit_effects"])),
                ]),
            ),
            (232., tabs(&["grade.clips"])),
            (
                295.,
                row(vec![
                    (44., tabs(&["grade.wheels"])),
                    (26., tabs(&["grade.curves"])),
                    (30., tabs(&["grade.scopes"])),
                ]),
            ),
        ]),
    );
    add(
        "leonardo_deliver",
        "Deliver",
        "edit",
        "pr",
        row(vec![
            (34., tabs(&["pr.export"])),
            (
                66.,
                col(vec![
                    (65., tabs(&["edit_program"])),
                    (35., tabs(&["edit_timeline"])),
                ]),
            ),
        ]),
    );
    add(
        "blend",
        "BetterBlend",
        "motion",
        "ae",
        col(vec![
            (
                68.,
                row(vec![
                    (19., tabs(&["blend.objects", "project"])),
                    (57., tabs(&["composition"])),
                    (
                        24.,
                        tabs(&["blend.properties", "effect_controls", "effects"]),
                    ),
                ]),
            ),
            (32., tabs(&["timeline"])),
        ]),
    );
    add(
        "blender",
        "Blender layout",
        "motion",
        "ae",
        row(vec![
            (
                81.5,
                col(vec![
                    (90., tabs(&["composition"])),
                    (10., tabs(&["timeline"])),
                ]),
            ),
            (
                18.5,
                col(vec![
                    (26., tabs(&["blend.objects"])),
                    (74., tabs(&["blend.properties"])),
                ]),
            ),
        ]),
    );
}

// Motion and Blend share an editor, as do Edit and Leonardo. Each face
// still has its own front tab and playhead.
type FaceViews = [Option<(PrimPath, Option<Time>)>; 6];

#[derive(Default)]
pub(super) struct Navigator {
    animation: animation::Transition,
    chooser: Option<switcher::Chooser>,
    hover: Option<(usize, f64)>,
    trail: Vec<Parent>,
    copied: Vec<PrimPath>,
    last: [Option<String>; 6],
    views: FaceViews,
    restoring: bool,
    origin: Option<(animation::Anchor, bool)>,
    // Only the supplied walkthrough has first-visit bookmarks.
    tutorial: [Option<PrimPath>; 2],
}
struct Parent {
    workspace: String,
    title: String,
    selected: Option<PrimPath>,
    clip: Option<PrimPath>,
    anchor: animation::Anchor,
}

#[derive(Deserialize)]
struct Entry {
    path: PrimPath,
    face: String,
    layer: Option<PrimPath>,
    clip: Option<PrimPath>,
    time: Option<Time>,
    #[serde(default)]
    source: Source,
    rect: [f32; 4],
}

pub fn workspace(ctx: &Context) -> Option<String> {
    ctx.data(|d| d.get_temp(egui::Id::new("suite.workspace")))
}
pub fn enabled(ctx: &Context) -> bool {
    workspace(ctx).is_some()
}
/// The editing workspace for a live still, including a subtree of its artwork.
pub fn document_face(stage: &Stage, item: &PrimPath) -> Option<&'static str> {
    let v = stage.prim(item)?;
    if bae_model::document::is_art(&v) {
        Some("draw")
    } else {
        bae_model::document::is_still(&v).then_some("photo")
    }
}

pub fn bounds(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.right(), r.bottom()]
}

impl Workbench {
    pub(super) fn suite_index(&self) -> usize {
        match self.active.as_str() {
            "blend" | "blender" => 5,
            "leonardo" | "leonardo_color" | "leonardo_deliver" => 4,
            _ => FACES
                .iter()
                .position(|f| f.0 == self.craft_id())
                .unwrap_or(0),
        }
    }

    pub fn suite_open(&mut self, path: Option<&Path>) {
        if let Some(nav) = &mut self.suite {
            nav.trail.clear();
            if path.is_none() {
                nav.views = Default::default();
                nav.restoring = false;
            }
            nav.tutorial = Default::default();
            nav.copied.clear();
            nav.origin = None;
            if let Some(path) = path {
                self.switch_workspace(face_for(path));
            }
        }
    }

    pub fn walkthrough(&mut self, target: &str, intro: PrimPath, cube: PrimPath) {
        if let Some(nav) = &mut self.suite {
            nav.tutorial = if target == "blend" {
                [Some(intro), None]
            } else {
                [None, Some(cube)]
            };
            nav.last[4] = Some("leonardo_color".into());
            self.switch_workspace(target);
        }
    }

    pub(super) fn publish_face(&self) {
        if self.suite.is_some() {
            ACTIVE.store(self.suite_index(), std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn front_tab(&self) -> Option<(PrimPath, Option<Time>)> {
        let selection = self.craft()?.selection();
        Some((selection.open?, selection.time))
    }

    pub fn face_views(&self) -> Option<serde_json::Value> {
        let mut views = self.suite.as_ref()?.views.clone();
        views[self.suite_index()] = self.front_tab();
        serde_json::to_value(views).ok()
    }

    pub fn restore_face_views(&mut self, saved: Option<&serde_json::Value>) {
        if let Some(nav) = &mut self.suite {
            nav.views = saved
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            // The project suffix can still select another face before frame one.
            nav.restoring = saved.is_some();
        }
    }

    pub(super) fn remember_face(&mut self) {
        if self.suite.is_none() {
            return;
        }
        let index = self.suite_index();
        let tab = self.front_tab();
        if let Some(nav) = &mut self.suite {
            nav.last[index] = Some(self.active.clone());
            if !nav.restoring {
                nav.views[index] = tab;
            }
        }
    }

    fn show_face(&self, stage: &Stage) {
        if let Some(nav) = &self.suite
            && let Some((path, time)) = &nav.views[self.suite_index()]
            && let Some(craft) = self.craft()
            && craft.open().contains(path)
        {
            craft.show(stage, path, *time);
        }
    }

    fn choose(&mut self, index: usize, stage: &Stage) {
        let Some(nav) = &self.suite else { return };
        if self.suite_index() == index {
            return;
        }
        let id = nav.last[index]
            .clone()
            .unwrap_or_else(|| FACES[index].0.into());
        if self.switch_workspace(&id) {
            self.show_face(stage);
        }
    }

    fn suite_title(&self, stage: &Stage) -> String {
        let name = self.craft().and_then(|c| c.selection().open).map(|p| {
            stage
                .prim(&p)
                .and_then(|v| v.value("name"))
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| p.name().to_owned())
        });
        name.unwrap_or_else(|| FACES[self.suite_index()].1.into())
    }

    pub(super) fn enter(&mut self, inv: &Invocation, stage: &Stage) {
        let Ok(e) = serde_json::from_value::<Entry>(inv.params.clone()) else {
            self.unfinished();
            return;
        };
        let [l, t, r, b] = e.rect;
        let rect = Rect::from_min_max(pos2(l, t), pos2(r, b));
        let selected = e.layer.or_else(|| e.clip.clone());
        let anchor = animation::Anchor {
            source: e.source,
            path: selected.clone().unwrap_or_else(|| e.path.clone()),
            rect,
        };
        let parent = Parent {
            workspace: self.active.clone(),
            title: self.suite_title(stage),
            selected,
            clip: e.clip,
            anchor: anchor.clone(),
        };
        let Some(preset) = self.preset(&e.face) else {
            self.unfinished();
            return;
        };
        let previous = self.suite_index();
        let tab = self.front_tab();
        if !self
            .crafts
            .get(&preset.craft)
            .is_some_and(|c| c.show(stage, &e.path, e.time))
        {
            self.unfinished();
            return;
        }
        let nav = self.suite.as_mut().unwrap();
        if e.face == "blend" || e.face == "motion" {
            nav.tutorial = Default::default();
        }
        nav.trail.push(parent);
        nav.origin = Some((anchor, false));
        self.switch_workspace(&e.face);
        // show() may have changed the very same editor before the switch.
        self.suite.as_mut().unwrap().views[previous] = tab;
    }
    fn back(&mut self, stage: &Stage, index: usize) {
        while let Some(nav) = &mut self.suite {
            if nav.trail.len() <= index {
                break;
            }
            let parent = nav.trail.pop().unwrap();
            nav.origin = Some((parent.anchor, true));
            let time = self.crafts.get("motion").and_then(|c| c.selection().time);
            self.switch_workspace(&parent.workspace);
            if let (Some(craft), Some(p)) = (self.craft(), parent.selected) {
                let t = parent
                    .clip
                    .as_ref()
                    .and_then(|clip| craft.sequence_time(stage, clip, time?));
                craft.show(stage, &p, t);
            }
        }
    }

    fn unfinished(&mut self) {
        self.requests.invocations.push(Invocation::with_params(
            ids::NOTICE,
            json!({"text":tr("Not implemented yet.")}),
        ));
    }
    pub(super) fn suite_keys(&mut self, ctx: &Context, stage: &Stage) {
        let Some(nav) = &mut self.suite else {
            return;
        };
        if ctx.text_edit_focused() {
            if ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))
            }) {
                nav.copied.clear();
            }
            return;
        }
        if std::mem::take(&mut nav.restoring) {
            self.show_face(stage);
        }
        let face = self.suite_index();
        if matches!(face, 0 | 5)
            && let Some(path) = self.suite.as_mut().unwrap().tutorial[usize::from(face == 5)].take()
            && let Some(craft) = self.craft()
        {
            craft.show(stage, &path, Some(Time::from_seconds(2.16)));
        }
        self.clipboard(ctx, stage);
        if let Some(index) = input::destination(ctx) {
            self.suite.as_mut().unwrap().chooser = None;
            self.choose(index, stage);
            return;
        }
        if self.chooser_key(ctx, stage) {
            return;
        }
        if face == 4 {
            let input = input::profile(face);
            let source = self
                .dock
                .focused_panel()
                .is_some_and(|p| p.kind() == "edit_source");
            if input.pressed(ctx, "viewer.switch") {
                self.dock.focus_panel(&PanelId::new(if source {
                    "edit_program"
                } else {
                    "edit_source"
                }));
            }
            let zoom = if input.pressed(ctx, "viewer.fit") {
                Some(0_u32)
            } else if input.pressed(ctx, "viewer.actual") {
                Some(100_u32)
            } else {
                None
            };
            if let Some(zoom) = zoom {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(("viewer.zoom", source)), zoom));
            }
        }
        let nav = self.suite.as_ref().unwrap();
        let depth = nav.trail.len();
        if ctx.egui_is_using_pointer()
            || ctx
                .data(|d| d.get_temp::<bool>(egui::Id::new("blend.transform")))
                .unwrap_or_default()
        {
            return;
        }
        let escape = |i: &mut egui::InputState| i.consume_key(egui::Modifiers::NONE, Key::Escape);
        if let Some(id) = nav.animation.previous_workspace()
            && ctx.input_mut(escape)
        {
            let previous = id.to_owned();
            self.switch_workspace(&previous);
            return;
        }
        if depth == 0 {
            return;
        }
        let up = if cfg!(target_os = "macos") {
            egui::Modifiers::COMMAND
        } else {
            egui::Modifiers::ALT
        };
        if ctx.input_mut(|i| i.consume_key(up, Key::ArrowUp)) {
            self.back(stage, depth - 1);
        } else if ctx.input_mut(escape) {
            if !nav.animation.opening()
                && nav.trail[depth - 1].clip.is_none()
                && let Some(c) = self.craft()
                // Photo always restores its one active layer after deselection.
                && c.selection().parts.len() > usize::from(self.craft_id() == "photo")
            {
                c.clear_selection();
            } else {
                self.back(stage, depth - 1);
            }
        }
    }

    /// Keep a draggable title region between the document path and compact controls.
    pub(super) fn art_title(
        &mut self,
        ui: &mut Ui,
        stage: &Stage,
        rect: Rect,
        title: &str,
        dirty: bool,
    ) {
        let p = ui.painter();
        p.rect_filled(rect, 0., egui::Color32::from_gray(89));
        titlebar::page_controls(ui, rect, dirty);
        let x = rect.left() + 85.;
        let home = Rect::from_center_size(pos2(x, rect.center().y), vec2(27., 26.));
        let path = self.suite.as_ref().unwrap();
        let depth = path.trail.len();
        let icon = if depth == 0 {
            Icon::Home
        } else {
            Icon::ChevronLeft
        };
        icons::paint(p, home.shrink(5.), icon, color::ICON);
        let hit = ui.interact(home, ui.id().with("art.home"), egui::Sense::click());
        let mut back = hit
            .on_hover_text(tr(if depth == 0 { "Home" } else { "Back" }))
            .clicked()
            .then_some(depth.saturating_sub(1));
        let tools = rect.with_min_x(home.right()).with_max_x(rect.right() - 42.);
        let right = if tools.width() > 166. {
            self.application_tools(ui, tools, 1)
        } else {
            tools.right()
        };
        let left = home.right() + 8.;
        if right > left {
            let room = rect.with_min_x(left).with_max_x(right);
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(room)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            row.set_clip_rect(room);
            for (i, item) in self.suite.as_ref().unwrap().trail.iter().enumerate() {
                if row.link(&item.title).clicked() {
                    back = Some(i);
                }
                row.label("›");
            }
            let area = row.available_rect_before_wrap();
            if area.width() > 12. {
                let p = row.painter().with_clip_rect(area);
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    title,
                    egui::FontId::proportional(12.),
                    color::TEXT_STRONG,
                );
            }
        }
        if let Some(i) = back {
            if depth == 0 {
                self.requests
                    .invocations
                    .push(Invocation::new(ids::OPEN_PROJECT));
            } else {
                self.back(stage, i);
            }
        }
    }

    pub(super) fn suite_bar(
        &mut self,
        ui: &mut Ui,
        stage: &Stage,
        rect: Rect,
        switch_in_caption: bool,
    ) -> Rect {
        ui.painter().rect_filled(rect, 0., color::PANEL);
        let mut bar = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8., 0.)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let index = self.suite_index();
        let depth = self.suite.as_ref().unwrap().trail.len();
        if index == 3 && depth == 0 {
            ui.painter()
                .rect_filled(rect, 0., egui::Color32::from_gray(83));
            let home = Rect::from_center_size(rect.left_center() + vec2(23., 0.), vec2(28., 28.));
            icons::paint(ui.painter(), home.shrink(5.), Icon::Home, color::ICON);
            if ui
                .interact(home, ui.id().with("ps.home"), egui::Sense::click())
                .on_hover_text(tr("Open Project"))
                .clicked()
            {
                self.requests
                    .invocations
                    .push(Invocation::new(ids::OPEN_PROJECT));
            }
            let mut center = rect.with_min_x(home.right() + 4.);
            center.max.x -= if switch_in_caption { 8. } else { 42. };
            if center.width() > 200. {
                center.max.x = self.application_tools(ui, center, index);
            }
            return center;
        }
        let mut back = None;
        if bar.add_enabled(depth > 0, egui::Button::new("←")).clicked() {
            back = Some(depth - 1);
        }
        for (i, p) in self.suite.as_ref().unwrap().trail.iter().enumerate() {
            if bar.link(&p.title).clicked() {
                back = Some(i);
            }
            bar.label("›");
        }
        bar.strong(self.suite_title(stage));
        bar.separator();
        for (name, id) in [
            ("Open Project", ids::OPEN_PROJECT),
            ("Save As", ids::SAVE_AS),
        ] {
            if bar.button(tr(name)).clicked() {
                self.requests.invocations.push(Invocation::new(id));
            }
        }
        if index == 2 && bar.button(tr("Color page")).clicked() {
            self.switch_workspace("leonardo_color");
        }
        let mut center = bar.available_rect_before_wrap();
        if !switch_in_caption {
            bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(if index == 5 { 104. } else { 38. });
                if index == 5 {
                    self.layout_controls(ui, rect);
                }
                center.max.x = ui.available_rect_before_wrap().right();
            });
        }
        if matches!(index, 1..=3) && center.width() > 160. {
            center.max.x = self.application_tools(ui, center, index);
        }
        if let Some(i) = back {
            self.back(stage, i);
        }
        center
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Editor(std::sync::Mutex<crate::Selection>);

    impl Craft for Editor {
        fn workspace(&self) -> &str {
            "motion"
        }
        fn selection(&self) -> crate::Selection {
            self.0.lock().unwrap().clone()
        }
        fn open(&self) -> Vec<PrimPath> {
            ["/First", "/Second"]
                .map(|p| PrimPath::new(p).unwrap())
                .into()
        }
        fn show(&self, _: &Stage, path: &PrimPath, time: Option<Time>) -> bool {
            let mut s = self.0.lock().unwrap();
            s.open = Some(path.clone());
            s.time = time;
            true
        }
        fn project_opened(&self, _: &crate::Opened<'_>) {}
        fn save_view(&self, _: &mut serde_json::Map<String, serde_json::Value>) {}
        fn name_of(&self, _: &Stage, _: &PrimPath, _: &str) -> Option<(String, String)> {
            None
        }
    }

    #[test]
    fn shared_editors_keep_the_active_item_of_each_face() {
        let stage = Stage::new();
        let ctx = Context::default();
        for (one, two, key) in [
            ("motion", "blend", Key::Num1),
            ("edit", "leonardo", Key::Num3),
        ] {
            let presets = Arc::new(Registry::<WorkspacePreset>::new());
            for name in [one, two] {
                let preset = WorkspacePreset::new(name, "", Node::tabs(&[])).craft(one);
                presets
                    .register(bae_app::Owner::module("test"), name, preset)
                    .unwrap();
            }
            let editor = Arc::new(Editor::default());
            let crafts = Arc::new(Registry::<dyn Craft>::new());
            crafts
                .register_arc(bae_app::Owner::module("test"), one, editor.clone())
                .unwrap();
            let mut wb = Workbench::with_registries(
                Arc::new(Registry::new()),
                presets,
                Arc::new(Registry::new()),
                Arc::new(Registry::new()),
                Default::default(),
            )
            .with_crafts(crafts);
            wb.suite = Some(Navigator::default());
            wb.switch_workspace(one);
            editor.show(&stage, &editor.open()[0], Some(Time(50)));
            let expected = editor.selection();
            wb.switch_workspace(two);
            editor.show(&stage, &editor.open()[1], Some(Time(75)));
            let mut input = egui::RawInput::default();
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            });
            ctx.run_ui(input, |ui| wb.suite_keys(ui.ctx(), &stage))
                .textures_delta
                .clear();
            assert_eq!(wb.active_workspace(), one);
            assert_eq!(editor.selection(), expected);
            let views = wb.face_views();
            editor.show(&stage, &editor.open()[1], None);
            wb.restore_face_views(views.as_ref());
            ctx.run_ui(Default::default(), |ui| wb.suite_keys(ui.ctx(), &stage))
                .textures_delta
                .clear();
            assert_eq!(editor.selection(), expected);
        }
    }

    #[test]
    fn suite_suffixes() {
        for (face, _, ext) in super::FACES {
            assert_eq!(
                super::face_for(std::path::Path::new(&format!(
                    "Shot.{}",
                    ext.to_ascii_uppercase()
                ))),
                face
            );
        }
    }
}
