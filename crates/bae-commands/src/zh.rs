//! Chinese of what the commands say, for the shared table ([`crate::register_words`]).

pub(crate) const ZH: &[(&str, &str)] = &[
    (
        crate::mcp_cli::LOST,
        "工程里还有没存的改动，随这次运行一起丢掉了。脚本可以存盘：app.project.save(new File(路径))。",
    ),
    // bae pack
    ("packed", "已打包"),
    ("asset file(s)", "个素材文件"),
    ("trimmed", "已裁片"),
    ("warning", "警告"),
    (
        "“{file}” already exists; use --overwrite to replace it.",
        "“{file}”已存在；要替换请加 --overwrite。",
    ),
    (
        "“{file}” would overwrite the project or one of its assets.",
        "“{file}”会覆盖项目本身或它的素材。",
    ),
    (
        "{n} asset file(s) are missing; nothing was written.",
        "缺少 {n} 个素材文件，没有写出任何文件。",
    ),
];
