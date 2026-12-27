//! What did not come over from an After Effects project, in the user's words.

use bae_i18n::tr;
use bae_interop_ae::{EntryKind, ImportReport};

/// Section titles, in the report's order.
fn section(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Footage => "Footage not found",
        EntryKind::Effect => "Effects BAE does not have (kept as placeholders)",
        EntryKind::Property => "Properties and values",
        EntryKind::Export => "Not brought over from After Effects",
        EntryKind::Setting => "Project settings not applied",
    }
}

/// The plain-text report (also what Copy puts on the clipboard).
pub fn text(report: &ImportReport) -> String {
    let c = &report.counts;
    // Opened (File ▸ Open Project): the items are at the root, no folder.
    let summary = if report.folder.is_root() {
        "{comps} comps, {layers} layers, {keys} keyframes, {expressions} expressions and {effects} effects opened."
    } else {
        "{comps} comps, {layers} layers, {keys} keyframes, {expressions} expressions and {effects} effects imported into “{folder}”."
    };
    let mut out = tr(summary)
        .replace("{comps}", &c.comps.to_string())
        .replace("{layers}", &c.layers.to_string())
        .replace("{keys}", &c.keyframes.to_string())
        .replace("{expressions}", &c.expressions.to_string())
        .replace("{effects}", &c.effects.to_string())
        .replace("{folder}", report.folder.name());
    if report.is_clean() {
        out.push_str("\n\n");
        out.push_str(tr("Everything in the After Effects project came over."));
        return out;
    }
    for kind in [
        EntryKind::Footage,
        EntryKind::Effect,
        EntryKind::Property,
        EntryKind::Export,
        EntryKind::Setting,
    ] {
        let mut entries = report.of(kind).peekable();
        if entries.peek().is_none() {
            continue;
        }
        out.push_str("\n\n");
        out.push_str(tr(section(kind)));
        for e in entries {
            out.push_str("\n• ");
            if !e.location.is_empty() {
                out.push_str(&e.location);
                out.push_str(" — ");
            }
            out.push_str(&e.what);
            out.push_str(": ");
            out.push_str(tr(&e.detail));
        }
    }
    out
}

/// Chinese strings (AE's Simplified Chinese terms).
pub(crate) const ZH: &[(&str, &str)] = &[
    (
        "{comps} comps, {layers} layers, {keys} keyframes, {expressions} expressions and {effects} effects opened.",
        "已打开 {comps} 个合成、{layers} 个图层、{keys} 个关键帧、{expressions} 个表达式和 {effects} 个效果。",
    ),
    (
        "not read from .aep files yet: export the project with the BAE script to bring it over",
        "暂时不能从 .aep 文件读取：用 BAE 导出脚本导出项目即可带过来",
    ),
    ("a blend mode BAE does not know", "BAE 不认识的混合模式"),
    (
        "gradient midpoints other than 50% are not kept: BAE blends the stops evenly",
        "不是 50% 的渐变中点没有保留：BAE 在色标之间均匀过渡",
    ),
    (
        "keyframes stored in a way BAE cannot read yet",
        "关键帧的存储方式 BAE 暂时读不了",
    ),
    ("footage whose source could not be read", "读不出来源的素材"),
    ("Footage not found", "找不到的素材"),
    (
        "Effects BAE does not have (kept as placeholders)",
        "BAE 没有的效果（保留为占位）",
    ),
    ("Properties and values", "属性和值"),
    (
        "Not brought over from After Effects",
        "没有从 After Effects 带过来的内容",
    ),
    ("Project settings not applied", "没有应用的工程设置"),
    (
        "{comps} comps, {layers} layers, {keys} keyframes, {expressions} expressions and {effects} effects imported into “{folder}”.",
        "已导入 {comps} 个合成、{layers} 个图层、{keys} 个关键帧、{expressions} 个表达式和 {effects} 个效果，放在“{folder}”里。",
    ),
    (
        "Everything in the After Effects project came over.",
        "After Effects 工程的内容已全部导入。",
    ),
    (
        "not available in BAE: kept as a placeholder with its settings",
        "BAE 里没有这个效果：保留为占位，设置都在",
    ),
    (
        "animated in AE; kept, but BAE does not use it yet",
        "在 AE 里有动画；已保留，但 BAE 暂时不使用",
    ),
    (
        "keyframes dropped: BAE cannot animate this setting (the first value is used)",
        "关键帧没有导入：BAE 不能给这个设置做动画（用第一个值）",
    ),
    (
        "BAE does not come with this LUT: load its file in the effect to see it (kept for AE)",
        "BAE 不带这个 LUT：在效果里加载它的文件才看得到（已为 AE 保留）",
    ),
    (
        "value BAE does not support; kept as AE data",
        "BAE 不支持这个值；作为 AE 数据保留",
    ),
    (
        "color profile BAE does not have: the project's working space is used",
        "BAE 没有这个颜色配置文件：改用项目工作空间",
    ),
    (
        "text animator property BAE does not apply yet: kept as AE data",
        "BAE 暂时不应用的文字动画器属性：作为 AE 数据保留",
    ),
    (
        "file not found: imported as missing footage (File ▸ Replace Footage relinks it)",
        "找不到文件：作为缺失素材导入（文件 ▸ 替换素材 可以重新链接）",
    ),
    (
        "gradient colors could not be read in AE (BAE uses its default)",
        "AE 里读不到渐变颜色（BAE 用默认值）",
    ),
    (
        "AE does not let scripts read this value (curves, levels…)",
        "AE 不允许脚本读取这个值（曲线、色阶等）",
    ),
    ("property path too long to export", "属性路径太长，没有导出"),
    (
        "the expression had an error in AE",
        "这个表达式在 AE 里有错误",
    ),
    (
        "the footage was missing in AE",
        "这个素材在 AE 里就是缺失的",
    ),
    ("collecting the file failed in AE", "在 AE 里收集文件失败"),
    ("AE could not read this property", "AE 读不出这个属性"),
    (
        "AE reported an invalid number (written as 0)",
        "AE 给出了无效数值（写成了 0）",
    ),
    ("an AE setting BAE does not know", "BAE 不认识的 AE 设置"),
    ("a value type AE does not document", "AE 没有说明的值类型"),
];
