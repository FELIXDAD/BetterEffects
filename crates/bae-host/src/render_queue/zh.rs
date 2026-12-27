//! Chinese of what the render queue says and lists (AE 2026's words, `docs/glossary.md`).

use super::*;

pub(crate) const ZH: &[(&str, &str)] = &[
    (
        BARS_MISSING,
        "“{file}”的文件丢失，渲染成了彩条（图层 {layers}，第 {frames} 帧）",
    ),
    (
        BARS_UNREADABLE,
        "“{file}”读不出来，渲染成了彩条（图层 {layers}，第 {frames} 帧）：{why}",
    ),
    ("Plus Settings", "增加设置"),
    ("Plus Per Frame Info", "增加每帧信息"),
    ("Comp Name", "合成名称"),
    ("Best Settings", "最佳设置"),
    ("DV Settings", "DV 设置"),
    ("Draft Settings", "草图设置"),
    ("Multi-Machine Settings", "多机设置"),
    ("Comp and Output Module Name", "合成和输出模块名称"),
    ("Project and Comp Name", "项目和合成名称"),
    ("Comp Name and Dimensions", "合成名称和尺寸"),
    ("Comp and Frame Range", "合成和帧范围"),
    ("Comp Name and Date/Time", "合成名称和日期/时间"),
    ("Comp Folder and Name", "合成文件夹和名称"),
    ("Comp Name and Aspect Ratio", "合成名称和长宽比"),
    ("Render Next to Project File", "项目文件旁边的渲染"),
    ("AIFF 48kHz", "AIFF 48kHz"),
    ("Alpha Only", "仅 Alpha"),
    (
        "H.264 - Match Render Settings - 15 Mbps",
        "H.264 - 匹配渲染设置 - 15 Mbps",
    ),
    (
        "H.264 - Match Render Settings - 40 Mbps",
        "H.264 - 匹配渲染设置 - 40 Mbps",
    ),
    (
        "H.264 - Match Render Settings - 5 Mbps",
        "H.264 - 匹配渲染设置 - 5 Mbps",
    ),
    ("High Quality", "高品质"),
    ("High Quality with Alpha", "具有 Alpha 的高品质"),
    ("Lossless", "无损"),
    ("Lossless with Alpha", "使用 Alpha 无损耗"),
    ("Multi-Machine Sequence", "多机序列"),
    ("Photoshop", "Photoshop"),
    ("TIFF Sequence with Alpha", "带有 Alpha 的 TIFF 序列"),
    ("Errors Only", "仅错误"),
    ("Done (with Warnings)", "完成（有警告）"),
    ("Format", "格式"),
    ("Channels", "通道"),
];
