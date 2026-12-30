//! Layer > Un-precompose. In the shared shortcut, shape groups take precedence.

use crate::session::{Pending, SharedSession};
use bae_model::{PrimPath, Stage};
use bae_motion::query;
use bae_ui::{PanelContext, tr};

pub(crate) const TITLE: &str = "Un-precompose";

pub(crate) fn enabled(stage: &Stage, resources: &bae_app::Resources) -> bool {
    let session = crate::common::session(resources);
    let s = session.lock();
    !s.selected_layers.is_empty()
        && s.selected_layers
            .iter()
            .all(|l| !query::is_locked(stage, l) && query::precomp_source(stage, l).is_some())
        && !bae_ui::read_only::ProjectReadOnly::of(resources)
}

pub(crate) fn run(cx: &mut PanelContext<'_>, session: &SharedSession) {
    let layers = session.lock().selected_layers.clone();
    if layers.is_empty() {
        cx.notice(tr("Select pre-comp layers only."));
        return;
    }
    let issues = bae_motion::unprecompose::problems(cx.stage, &layers);
    let label = |path: &PrimPath, attr: &str| {
        crate::props::prop_label(cx.stage, path, attr)
            .map_or_else(|| attr.to_owned(), |name| tr(&name).to_owned())
    };
    let describe = |p: &bae_motion::unprecompose::Problem| {
        format!("{} — {}", p.subject(cx.stage, label), tr(p.reason))
    };
    if issues.iter().any(|issue| issue.blocking) {
        let mut lines = vec![tr("These layers cannot be expanded.").to_owned()];
        lines.extend(issues.iter().filter(|p| p.blocking).map(describe));
        crate::dialogs::alert(cx, tr(TITLE), lines.join("\n"));
        return;
    }
    let Some(comp) = query::owning_comp(cx.stage, &layers[0]) else {
        return;
    };
    let changes = !issues.is_empty();
    let mut lines = Vec::new();
    if changes {
        lines.push(
            tr("The following settings or clipping may be lost. Picture or sound may change.")
                .to_owned(),
        );
        lines.extend(issues.iter().map(describe));
    }
    let mut links = Vec::new();
    for child in query::comp_layers(cx.stage, &comp) {
        if let Some(parent) = cx
            .stage
            .prim(&child)
            .and_then(|v| v.value("parent")?.as_prim_ref())
            && layers.contains(parent)
            && !layers.contains(&child)
        {
            links.push(format!(
                "{} → {}",
                query::display_name_of(cx.stage, &child),
                query::display_name_of(cx.stage, parent)
            ));
        }
    }
    if !links.is_empty() {
        lines.push(
            tr("These layers will follow a null with the original parent’s transform.").to_owned(),
        );
        lines.extend(links);
    }
    if lines.is_empty() {
        invoke(cx, session, &layers, false);
    } else {
        crate::dialogs::open(
            cx.resources,
            crate::dialogs::Dialog::Unprecompose(Confirmation {
                layers,
                changes,
                message: lines.join("\n"),
                revision: cx.stage.revision(),
            }),
        );
    }
}

fn invoke(
    cx: &mut PanelContext<'_>,
    session: &SharedSession,
    layers: &[PrimPath],
    allow_changes: bool,
) {
    if let Some(comp) = query::owning_comp(cx.stage, &layers[0]) {
        let before = query::comp_layers(cx.stage, &comp);
        session.lock().expect(Pending::NewLayers { comp, before });
        cx.invoke_with(
            "layer.unprecompose",
            serde_json::json!({"layers":layers, "allow_changes":allow_changes}),
        );
    }
}

#[derive(Clone, Debug)]
pub struct Confirmation {
    pub layers: Vec<PrimPath>,
    pub message: String,
    changes: bool,
    revision: u64,
}

impl Confirmation {
    pub(crate) fn show(
        &self,
        ctx: &egui::Context,
        cx: &mut PanelContext<'_>,
        session: &SharedSession,
    ) -> bool {
        use bae_ui::dialog::{self, Outcome};
        let id = egui::Id::new("bae-ui-motion.unprecompose");
        let answer = dialog::window(ctx, id, tr(TITLE), |ui| {
            ui.set_max_width(420.);
            egui::ScrollArea::vertical()
                .max_height(280.)
                .show(ui, |ui| ui.label(&self.message));
            if !self.changes {
                return dialog::buttons_labeled(ui, true, tr(TITLE), tr("Cancel"));
            }
            // Only a deliberate click accepts a change. Enter and Escape both cancel.
            if dialog::keys(ui.ctx(), true) != Outcome::None {
                return Outcome::Cancel;
            }
            ui.add_space(9.);
            let mut action = Outcome::None;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mac = cfg!(target_os = "macos");
                    for cancel in [!mac, mac] {
                        let label = if cancel {
                            tr("Cancel")
                        } else {
                            tr("Un-precompose Anyway")
                        };
                        if dialog::pill(ui, label, cancel, true).clicked() {
                            action = if cancel { Outcome::Cancel } else { Outcome::Ok };
                        }
                    }
                });
            });
            action
        });
        match answer {
            Some(Outcome::Ok) => {
                if self.revision == cx.stage.revision() {
                    invoke(cx, session, &self.layers, self.changes);
                } else {
                    cx.notice(tr(
                        "The project changed. Check the selection and try again.",
                    ));
                }
                false
            }
            Some(Outcome::Cancel) => false,
            Some(Outcome::None) => true,
            None => !dialog::closed_by_title_bar(ctx, id),
        }
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    (
        "Essential Properties override the source composition.",
        "该实例的基本属性覆盖了源合成中的设置。",
    ),
    (
        "Audio levels apply to the entire pre-comp.",
        "音频电平作用于整个预合成。",
    ),
    (
        "These layers will follow a null with the original parent’s transform.",
        "以下图层将改用空对象作父级，保留原来的父级变换。",
    ),
    ("These layers cannot be expanded.", "以下图层无法解开。"),
    (
        "The following settings or clipping may be lost. Picture or sound may change.",
        "解开后可能丢失以下设置或裁切，画面或声音可能改变。",
    ),
    ("Un-precompose Anyway", "仍然解开"),
    (
        "The project changed. Check the selection and try again.",
        "工程已更改，请核对选择后重试。",
    ),
    (
        "The compositions have different dimensions.",
        "内外合成的尺寸不同。",
    ),
    (
        "The compositions have different pixel aspect ratios.",
        "内外合成的像素长宽比不同。",
    ),
    (
        "The compositions have different frame rates.",
        "内外合成的帧速率不同。",
    ),
    (
        "Content outside the source composition may become visible.",
        "原来被源合成边框裁掉的部分可能露出。",
    ),
    (
        "The source composition preserves its own frame rate.",
        "源合成保留了自身的帧速率。",
    ),
    (
        "Reversed pre-comp timing changes which boundary frames are visible.",
        "预合成时间反向后，解开会改变出入点处可见的帧。",
    ),
    ("Select pre-comp layers only.", "请只选择预合成图层。"),
    ("The pre-comp layer is locked.", "预合成图层已锁定。"),
    (
        "Effects apply to the combined image.",
        "效果作用于合成后的画面。",
    ),
    (
        "Layer styles apply to the combined image.",
        "图层样式作用于合成后的画面。",
    ),
    (
        "Blending depends on the combined image.",
        "混合模式或保留透明度依赖合成后的画面。",
    ),
    (
        "A track matte clips the combined image.",
        "轨道遮罩作用于合成后的画面。",
    ),
    (
        "Time remapping changes the source time.",
        "时间重映射改变了源时间。",
    ),
    (
        "Group opacity cannot be applied to overlapping layers separately.",
        "整体不透明度不能分别应用到重叠图层。",
    ),
    (
        "Motion blur applies to the pre-comp.",
        "预合成开启了运动模糊。",
    ),
    (
        "A 3D layer requires Collapse Transformations.",
        "包含 3D 图层，未开启折叠变换。",
    ),
    (
        "Layer switches change how this group renders.",
        "调整图层、参考图层、帧混合或自动定向会改变渲染结果。",
    ),
    (
        "Solo would change which layers are visible.",
        "独奏会改变可见图层。",
    ),
    ("The source composition is empty.", "源合成为空。"),
    (
        "This layer depends on the source composition's rendering context.",
        "此图层依赖源合成的混合、调整或摄像机环境。",
    ),
    (
        "Combined time stretch is outside the supported range.",
        "合并后的时间伸缩超出范围。",
    ),
    (
        "This layer uses the selected layer as a track matte.",
        "此图层将选中图层用作轨道遮罩。",
    ),
    ("Masks clip the combined image.", "蒙版作用于合成后的画面。"),
    (
        "An expression references the selected layer and cannot be redirected.",
        "表达式引用选中图层，无法自动改指。",
    ),
    (
        "This expression looks up layers by number. Layer numbers change after expansion.",
        "按编号找图层，解开后编号会变。",
    ),
    (
        "An expression uses time in a shifted or stretched composition.",
        "表达式使用 time，预合成的起点或时间伸缩会改变结果。",
    ),
    (
        "An expression depends on another layer, a composition, an index or a marker.",
        "表达式依赖其他图层、合成、索引或标记。",
    ),
    (
        "A locked child cannot be reparented.",
        "子图层已锁定，无法更改父级。",
    ),
    (
        "A property references the selected layer.",
        "此属性引用了选中的图层。",
    ),
];
