# Mercury Transmit 副屏预览验收

## 已核对

- [旧版配置](https://github.com/FELIXDAD/BetterEffects/actions/runs/53111213291)复现了视频设置置灰、快捷键找不到动作。[新版定向检查](https://github.com/FELIXDAD/BetterEffects/actions/runs/53112649243)在 Ubuntu 通过 9 项，在 Windows 通过 13 项和外壳 Clippy。Ubuntu 用 Mesa Vulkan 直接测输出着色器，桌面集成在 Windows 测。
- [Windows 单屏双窗口](https://github.com/FELIXDAD/BetterEffects/actions/runs/53116346924)使用 DX12 软件适配器。右半屏 960 × 1080，640 × 360 合成等比例显示为 960 × 540，上下各 270 像素黑边。画面没有窗口边框、手柄和文字。首次切换、焦点、Esc 和再次开关通过。关闭后台停用选项后，主窗最小化的四次采样中，红条中心距采样起点分别为 251.5、475.5、274 和 430.5 像素。另用两行模拟设备检查视频页，中英文 100% 和 150% 四张图中的名称、分辨率和复选框都已按列对齐。
- 第一次模拟设备丢失时，副屏恢复，主窗口的交换链却报错。重建前让旧设备清理已完成的工作，验收脚本也增加了主窗口呈现检查。[Windows 恢复补验](https://github.com/FELIXDAD/BetterEffects/actions/runs/53118614211)中旧线程退出，主窗和副屏均恢复，两秒后仍在更新，恢复提示只出现在主窗。
- [Mac 单屏双窗口](https://github.com/FELIXDAD/BetterEffects/actions/runs/53121791838)在 Metal 虚拟设备上通过。Control+Shift+/ 开关、Esc、主窗口焦点和模拟丢失后的两窗恢复均通过。右半屏 512 × 768，画面 512 × 288。系统确认主窗最小化后，四帧红条中心距采样起点分别为 371、203.5、156 和 335 像素。Mac 截图顶部的小蓝紫点是 macOS 自己的录屏或截屏指示点。截图工具开启时，系统会在每块屏的菜单栏高度绘制该点。BAE 输出的画面不含这个指示点。

单屏测试没有测量实机双屏的帧率、异刷新率、混合 HDR、热插拔或睡眠唤醒。发布体积由统一基线测量。

## 使用

在“首选项 ▸ 视频”启用 Mercury Transmit，勾选一块或多块显示器。勾选立即预览，取消会还原。默认关闭。第一次按数字键盘 / 或 Mac 的 Control+Shift+/ 时，如果没有选过屏幕，就用主窗口所在屏之外的第一块。鼠标在副屏时按 Esc 关闭，选择保留。

主窗口所在屏列出名称和分辨率，不能勾选输出，以免盖住编辑器。只有一块屏时显示“没有第二块屏幕”。本版只列系统显示器，未接专业视频输出卡。需要最小化或切到其他软件继续观看时，取消“在后台时关闭视频输出”。

[Adobe 视频预览帮助](https://helpx.adobe.com/after-effects/desktop/view-and-preview/preview-video-and-audio/video-preview-using-mercury-transmit.html)和[AE 首选项记录](../reference/ae/ui/preferences-dialog.md)给出了设备列表、快捷键和预览范围。首次自动选屏和保护主窗口是本版的选择。快速草稿和绘制线框时保留上一张完整画面。

## 数据流和边界

- 合成、图层和素材查看器从同一个视口纹理表取画面。保留像素长宽比、选区位置和播放缓存引用。只对这一张纹理做缩放、黑底合成和目标屏色彩转换。控件、辅助线和手柄没有进入纹理。关闭后没有视频窗口、线程、轮询定时器或额外 GPU 提交。
- 逐帧播放仍由主窗口原有逻辑决定。每块副屏有独立的交换链和呈现线程，只留最新的待显示帧。主窗口完全不可见时，继续运行查看器，按现有的播放时钟推进，不等主窗口呈现回调。多个输出仍共享 GPU 队列和带宽，是否达到 1% 以内要看实测。
- HDR 沿用主窗口的扩展色彩空间、目标屏白点和显示变换。主屏 SDR、副屏 HDR 时，当前仍跟随多窗口逻辑，共用浮点预览纹理。必须单独测这组配置。降速超过 1% 时，主窗口需保留原格式，由副屏转换已有纹理，再复测。
- Windows 两块显卡各接一块屏时，始终用查看器所在的 GPU 创建设备和第二条交换链。跨显卡呈现由 [Windows 和驱动](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/supporting-caso)处理，系统可能有跨适配器复制。应用没有逐帧读回、CPU 转码或回传。适配器不能呈现时停用该输出并提示设备不可用。可恢复的设备丢失会重新建窗。Windows 报告 D3D12 设备真正移除时沿用原有工程保护和退出流程。

## 验收安排

1. 首选项检查 `video_devices` 和 `unsupported_settings`，查看器检查 `transmit`、`shortcuts_changed_in_ae` 和目录一致性，外壳检查 `transmit`、`hdr_frames`、`window_import_from_ae`。GPU 测试须有可用适配器，不能把跳过算通过。
2. 只在无人操作的 Windows 和 Mac 桌面运行下方脚本。需要 Pillow，Mac 需录屏和辅助功能权限。参数是可执行文件路径和一个不存在的新目录。脚本只在该目录创建独立的设置和合成，使用真实窗口，主屏右半边作测试输出，不安装虚拟显示驱动。
3. 核对第一次切换、主窗口焦点、上下黑边、最小化后红条是否移动、Esc、快捷键开关、模拟设备丢失后旧线程退出和新设备重新出画。检查输出目录中的 PNG 与 `window/run.log`。另看 Windows 100% 和 150% 下中英文视频页，对齐屏幕名、分辨率与复选框。检查即时预览与取消、切换查看器、拖动时间线、改参数、四分之一分辨率、快速草稿、线框、遮挡和后台开关。
4. 实机双屏先在专用设置中选一块实际副屏。把该机的 `preferences.json` 路径传给 `--profile`，脚本只读取设备选择。在 60 Hz 和 144 Hz 组合上正反各看一次。另测一次 SDR 主屏和 HDR 副屏组合，加 `--mixed-hdr` 校验日志。检查拔插、睡眠唤醒、两块显卡和广色域。单屏半窗不能证明这些项目。
5. 用相同发布配置、工具链和功能集构建基线和当前版本，核对 `cargo xtask size`。传入基线可执行文件后脚本另报文件字节差，上限 40 KiB。4K60、1080p120 各开关一次，同一工程强制全分辨率，20 秒去掉头 2 秒，按主窗口每秒实际显示的画面数比较。记录 `results.json` 和各次原始日志，目标帧率不足或绝对变化超过 1% 都不能算通过。

```sh
python3 tools/perf/transmit.py "$BAE" "$OUT/window" --window
python3 tools/perf/transmit.py "$BAE" "$OUT/dual" --bench --profile "$PREFS" --baseline "$BASE"
python3 tools/perf/transmit.py "$BAE" "$OUT/mixed" --bench --profile "$PREFS" --mixed-hdr
```
