# 发布前实包走查
`seal_` 开头的脚本用于发布前检查 Windows 和 macOS 的实际安装包，每个版本都用这一套。

只在 GitHub Actions 的一次性 Windows 或 macOS 桌面运行。走查会切换分辨率、移动鼠标并启动和关闭测试程序。不要在日常使用的桌面上运行。

入口为 `tools/windows/seal_package.py`。解包前先在工作流里核对安装包的来源和散列。每次传入独立的输出目录，保留截图、读回值和日志。

- `python tools/windows/seal_package.py package results/mac --only position anchor` 只检查分离位置路径和锚点路径。要求实际拖动第二个关键帧，其他分量保持原值，一次撤销后完整恢复。
- `--dialogs` 测试对话框。滚动区域内的按钮以完全露出时的坐标为准，固定的决定按钮不能被滚动带走。
- Windows 的 `--menus bar` 和 `--menus popup` 分别检查主菜单和弹出菜单。原生长菜单用方向键滚到目标后，仍然要用鼠标验证实际高亮。
- `--group 1`、`--group 2`、`--group 3` 分三组运行反馈检查。汇总两端记录后用 `python tools/windows/seal_014.py - results --report --complete` 检查缺项和缺图。

脚本文件名沿用最初的走查编号。换版本时同步核对 `seal_package.py` 的上一版整包 SHA-256、`seal_cases.py` 的更新前后版本和 `seal_014.py` 的结果标题。发布前不要使用 `--signed-update`。

走查逻辑的无窗口测试可用 `python -m unittest discover -s tools/windows -p 'test_seal_*.py'` 单独运行。
