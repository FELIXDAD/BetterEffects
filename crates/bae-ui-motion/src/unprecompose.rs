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
    if !issues.is_empty() {
        let mut lines = vec![tr("The picture would change. No layers were expanded.").to_owned()];
        for issue in issues {
            let name = query::display_name_of(cx.stage, &issue.layer);
            lines.push(format!("{} — {}", name, tr(issue.reason)));
        }
        crate::dialogs::alert(cx, tr(TITLE), lines.join("\n"));
        return;
    }
    let Some(comp) = query::owning_comp(cx.stage, &layers[0]) else {
        return;
    };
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
    if links.is_empty() {
        invoke(cx, session, &layers);
    } else {
        let message = format!(
            "{}\n{}",
            tr("These layers will follow a null with the original parent’s transform."),
            links.join("\n")
        );
        crate::dialogs::open(
            cx.resources,
            crate::dialogs::Dialog::ReparentOnExpand { layers, message },
        );
    }
}

fn invoke(cx: &mut PanelContext<'_>, session: &SharedSession, layers: &[PrimPath]) {
    if let Some(comp) = query::owning_comp(cx.stage, &layers[0]) {
        let before = query::comp_layers(cx.stage, &comp);
        session.lock().expect(Pending::NewLayers { comp, before });
        cx.invoke_with("layer.unprecompose", serde_json::json!({"layers":layers}));
    }
}

pub(crate) fn confirm(
    ctx: &egui::Context,
    cx: &mut PanelContext<'_>,
    session: &SharedSession,
    layers: &[PrimPath],
    message: &str,
) -> bool {
    use bae_ui::dialog::{self, Outcome};
    let id = egui::Id::new("bae-ui-motion.unprecompose");
    match dialog::window(ctx, id, tr(TITLE), |ui| {
        ui.set_max_width(420.);
        egui::ScrollArea::vertical()
            .max_height(280.)
            .show(ui, |ui| ui.label(message));
        dialog::buttons_labeled(ui, true, tr(TITLE), tr("Cancel"))
    }) {
        Some(Outcome::Ok) => {
            invoke(cx, session, layers);
            false
        }
        Some(Outcome::Cancel) => false,
        Some(Outcome::None) => true,
        None => !dialog::closed_by_title_bar(ctx, id),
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
    (
        "The picture would change. No layers were expanded.",
        "无法保证画面一致，未解开预合成。",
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
        "An expression depends on the layer or its composition.",
        "表达式引用了图层或所在合成。",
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
