# 界面皮肤

首选项 ▸ 外观 ▸ 主题 ▸ **皮肤**（macOS：设置 ▸ 外观）。选了马上生效，不用重启；在首选项里点“取消”会回到原来的皮肤，点“确定”才保存。皮肤能改变界面的配色、部件和图标，保留快捷键和操作；查看器里的画面、色块、拾色器里的颜色都不受皮肤影响（见 `docs/VISION.md` 第 11 条）。

外观页只显示当前皮肤的缩略图和名称。点击“更换…”打开四列皮肤卡片，向下滚动可以看到更多皮肤。按 Esc 或点面板外部收起。复制、导入和推荐布局在底部，导出和删除在“⋯”菜单中。选择自定义皮肤后可在卡片下方编辑。把指针停在卡片上 0.15 秒，整个界面会临时切换。移开恢复原样，点击卡片才选中。预览期间工程和预览缓存保持原样。

启动只读取选中的皮肤包。打开外观页后，其他皮肤包在后台读取。缺少所选皮肤的资源时，状态栏会提示皮肤名，本次使用经典。删除自定义皮肤并点“确定”后，已保存设置和草稿都不再引用的皮肤包也会删除。

## 第一次打开

全新安装时，初始外观和性能档位在同一个窗口里选择。默认选中“AE 经典”。点击“BAE”可以预览新配色和布局，点击“开始使用”后会保存为独立的 BAE 工作区。以后切回经典会回到默认工作区，仍可从工作区菜单找到 BAE。

第一次打开时，自动读取 After Effects 的脚本权限不会跳过外观选择。确认后，可以在首页手动导入 After Effects 设置。升级或已有导入记录的用户会保留原来的外观。

## 看不清界面时

按住 Shift 启动桌面应用，状态栏会显示“这次用经典皮肤打开”。原来的皮肤选择仍保存在首选项里。下次正常启动会恢复它。若要永久切回经典，请在外观页点选经典，再点“确定”。命令行和无窗口运行不受影响。

## 临时试用推荐布局

含布局的皮肤会显示“推荐布局…”按钮。选择“临时使用”并在首选项里点“确定”，才会调整面板和工具栏。换肤、切换工作区或重置工作区时恢复原布局。临时布局不会写入保存的工作区，键盘快捷键保持不变。

## 预设

0.2.17 里选过 BAE 的用户升级后仍看到原配色，名称变为靛夜，标识仍为 `bae`。要使用新的 BAE 外观，请选择 BAE 卡片。旧版本遇到 `bae-slate` 时回到经典外观。

| 皮肤 | id | 说明 | 颜色来源 |
|---|---|---|---|
| 经典 / Classic（默认） | `adobe` | 就是原来的样子：AE 26 实测的颜色。只有这一套能选“颜色主题”（最暗 / 暗 / 亮）。 | AE 26 实测（`crates/bae-ui/src/theme.rs`） |
| BAE | `bae-slate` | 炭灰色面板、蓝色活动标签和播放头。时间轴每行高 25 点，图层条用平面圆角。工具栏和常用面板使用自绘图标。 | BetterEffects 原创，见 `assets/skins/bae-slate.toml` 和 `assets/skins/icons/` |
| 靛夜 / Indigo Night | `bae` | BAE 自己的一套，取自应用图标：深蓝灰底（`#1b1f2e`），曲线的暖白，两个关键帧的青色 `#2fd2b8`（选中、焦点、可拖动的数值）和橙色 `#ff8a3d`（只用在当前时间指示器）。 | `assets/icons/app/bae.svg` |
| VS Code 深色+ 风格 | `vscode-dark` | 侧栏 `#252526`、编辑器 `#1e1e1e`、输入框 `#3c3c3c`、选中 `#04395e`、按钮 `#0e639c`。 | microsoft/vscode（MIT）：`src/vs/platform/theme/common/colors/*.ts`、`src/vs/workbench/common/theme.ts`、`extensions/theme-defaults/themes/dark_vs.json` |
| VS Code 浅色+ 风格 | `vscode-light` | 侧栏 `#f3f3f3`、编辑器白、选中 `#0060c0`、文字 `#616161` 加深到 `#3b3b3b`（`#616161` 在悬停底色上不到 4.5:1）。 | 同上，`light_vs.json` 和浅色默认值 |
| Codex 风格 | `codex` | 中性近黑（`#181818`、`#141414`），白字，白色主按钮配黑字，蓝色 `#339cff` 做焦点和数值，Codex 的紫色 `#ad7bf9` 做当前时间指示器。 | Codex 应用深色主题的设计令牌；openai/codex（Apache-2.0）`codex-rs/tui/styles.md`（Codex 用品红） |
| Claude Code 风格 | `claude` | 暖调深色（`#1f1e1d`、`#262624`），Claude 橙 `#d97757` 做按钮和当前时间指示器，选中名称用浅灰 `#e8e6dc`。 | anthropics/skills（Apache-2.0）`skills/brand-guidelines` 的品牌色 |
| One Dark 风格 | `one-dark` | Atom 的 One Dark：`#21252b` / `#282c34`，文字 `#abb2bf` 提亮到 `#b8bfca`（满足 AA），蓝色 `#61afef`，红色 `#e06c75` 做当前时间指示器。 | atom/atom（MIT）`packages/one-dark-ui`、`packages/one-dark-syntax` |
| Dracula 风格 | `dracula` | `#21222c` / `#282a36`，紫色 `#bd93f9`（数值、按钮、选中名称），粉色 `#ff79c6` 做当前时间指示器（Dracula 的活动边框色）。 | dracula/visual-studio-code（MIT）`src/dracula.yml` |
| Nord 风格 | `nord` | Polar Night 底（nord0–nord3），Snow Storm 文字，Frost `#88c0d0` 做强调和选中，Aurora 黄 `#ebcb8b` 做当前时间指示器。 | nordtheme/visual-studio-code（MIT） |
| GitHub 深色风格 | `github-dark` | Primer 深色：`#0d1117`、`#151b23`、强调 `#4493f8` / `#1f6feb`，下划线导航的珊瑚色 `#f78166` 做当前时间指示器；图层标签用 Primer 的 display 颜色。 | primer/primitives 11.10.1（MIT）`dist/css/functional/themes/dark.css` |

参考其他产品配色的预设名字都写“××风格 / ×× style”，只用颜色，不用这些产品的标志、图标和字体。许可说明见 `assets/skins/NOTICE`（随安装包发在 `ThirdPartyNotices/UI-Skins/`）。

## 写一份自己的皮肤

把下面的内容存成 UTF-8 的 `skin.toml`，然后在首选项里点“导入皮肤…”。它沿用靛夜的颜色，改用更宽松的控件、蓝色活动标签线和圆角图层条。文件里只写数据。

```toml
skin_version = 2
name = "Studio"
name_zh = "工作室"
base = "bae"

[shape]
density = "roomy"
radius = 3

[parts]
tabs = "accent"
tab_ink = "#8cbcf2"
tab_line = 2
control_height = 24

[timeline]
row_height = 25
bar = "flat"
bar_radius = 2
```

要换图标，在同一目录下建 `icons` 文件夹，把自己画的眼睛图标存为 `icons/Eye.svg`，再在文件末尾加上以下两行。

```toml
[icons]
Eye = "icons/Eye.svg"
```

[图标格式和示例](../spec/skin-format.md#图标)列出支持的路径和颜色。可以参考[内置 BAE 的完整文件](../../assets/skins/bae-slate.toml)。将背景图放在 TOML 旁边，在 `[background]` 中设置 `file = "background.png"` 和 `opacity = 0.9` 即可透出背景。低性能档自动使用不透明面板，查看器四周也始终不透背景。

旧版 BAE 只读取颜色。要把新配色给旧版使用，导出皮肤并发送其中写全了颜色的 TOML。旧版不用附带的图标和背景。

## 工作方式

界面代码照旧用 `theme::color` 里的 AE 颜色画（900 多处，不用改）。画完一帧、细分成三角形以后，`theme::apply_appearance` 把每个顶点的颜色换成皮肤里同一个角色的颜色，和 AE 的“颜色主题”调亮灰色是同一个地方：

- **灰色**按 AE 各个令牌的灰度做成一条对照表：`#000` 窗口底、`#0e` 输入框、`#1d` 面板、`#26` 时间轴、`#2a` 悬停、`#30` 图层行、`#3a` 分隔线、`#3d` 按下、`#4b` 控件边框、`#5a` 禁用文字、`#80` 次要文字、`#b1` 正文、`#d1` 强调文字、`#fff` 最亮的文字；两档之间按比例取中间色。浅色皮肤把这条表倒过来：深灰变浅，文字变深。
- **有自己角色的令牌**按颜色精确对应：强调色一族、当前时间指示器、选中行、选中名称的底色和文字、关键帧、按钮上的文字、工作区、标题栏、缓存绿、警告和错误。AE 里和别的东西同色的几个（选中行和 `#4b4b4b` 的边框、关键帧和正文、分隔线和输入框）把 AE 的值挪了一级（看不出来），好让皮肤分开上色；带透明度画的彩色令牌按允许的误差对应。
- **其他颜色不动**：图层标签色、图片、查看器的画面、拾色器和色块（画在一张单独的白纹理上，`theme::paint_true_color`）。
- **图标**画的时候按同样的规则着色（`icons/vector.rs` 用 `theme::shade`），所以浅色皮肤里图标变深；图标里固定颜色的那一层不变。
- 窗口的底色、Windows 的原生菜单和标题栏（深色 / 浅色跟着皮肤）、CEP 面板拿到的宿主颜色也用 `theme::shade` 换算。
- egui 自己的选中颜色（列表选中、文字选中）每帧按皮肤设：经典用 AE 的强调色，其他皮肤用 `accent_dim`。

## 颜色令牌

皮肤文件（TOML）的 `[colors]` 一节。预设每一项都写；自己写的文件缺的项从 `base` 指的预设取。旧文件省略 `base`、指定 `bae` 或指定找不到的预设时，从靛夜补齐颜色。

| 令牌 | 用途 | AE 的值 |
|---|---|---|
| `window` | 面板之间的缝、窗口底 | `#000000` |
| `panel` | 面板、对话框 | `#1d1d1d` |
| `surface` | 时间轴的时间图等次一级区域 | `#262626` |
| `field` / `field_hover` | 输入框、下拉框、列表；悬停时 | `#0e0e0e` / `#161616` |
| `row` | 时间轴的图层行、输入框边框 | `#303030` |
| `hover` / `pressed` | 悬停、按下 | `#2a2a2a` / `#3d3d3d` |
| `control` | 按钮边框、滑轨、菜单边框 | `#4b4b4b` |
| `selected` | 选中的行、打开的开关 | `#4b4b4b` |
| `name_field` / `name_text` | 选中项名称下的底色和名称文字 | `#b1b1b1` / `#1e1e1e` |
| `border` / `separator` | 分隔线、分组框；行与行之间的线 | `#3a3a3a` / `#0e0e0e` |
| `title_bar` / `title_text` | 标题栏、对话框标题栏 | `#22282b` / `#9ea4a7` |
| `text_bright` / `text_strong` / `text` / `text_dim` / `text_disabled` | 最亮 / 强调 / 正文（也是图标）/ 次要 / 禁用文字 | `#ffffff` / `#d1d1d1` / `#b1b1b1` / `#808080` / `#5a5a5a` |
| `accent` / `accent_hover` | 焦点、可拖动的数值、链接、选中的关键帧；悬停 | `#4096f3` / `#6caef6` |
| `accent_dim` | 安静的强调底色（上面是正文），列表选中 | `#2859a8` |
| `accent_fill` / `accent_fill_hover` / `on_accent` | 默认按钮、当前工具；悬停；上面的文字和图标 | `#2f6adf` / `#1a7cf0` / `#ffffff` |
| `playhead` | 当前时间指示器 | `#4096f3` |
| `keyframe` | 没选中的关键帧 | `#b1b1b1` |
| `work_area` | 工作区条 | `#5e5f5f` |
| `success` / `warning` / `error` | 缓存条、完成；警告；错误 | `#10bf20` / `#f28c1a` / `#e34a3c` |

`[labels]` 一节是 16 个图层标签色（`red`、`yellow`、`aqua`、`pink`、`lavender`、`peach`、`sea_foam`、`blue`、`green`、`purple`、`orange`、`brown`、`fuchsia`、`cyan`、`sandstone`、`dark_green`），按 AE 的名字各自配成这套皮肤里协调的颜色。首选项 ▸ 标签里改过的颜色优先，没改过的跟着皮肤。

## 审美要求（自动测试）

`crates/bae-ui/src/skin/tests.rs` 对经典以外的每套皮肤检查：

- 正文、强调文字、最亮文字在所有底色（面板、时间轴、输入框、悬停、按下、图层行、选中行、`accent_dim`）上 ≥ 4.5:1（WCAG AA 小字）；次要文字在面板、时间轴、输入框、图层行、悬停、选中行上 ≥ 4.5:1；可拖动的数值（强调色）在面板、时间轴、图层行、悬停上 ≥ 4.5:1；按钮文字、选中名称、标题栏文字 ≥ 4.5:1。
- 当前时间指示器、关键帧、选中的关键帧、焦点框、缓存条、警告和错误图标 ≥ 3:1（WCAG 非文字）。禁用文字按 WCAG 不要求对比度，但 ≥ 2:1，并且比次要文字暗。
- 16 个标签色两两的 OKLab 距离 ≥ 0.05（AE 自己的 Aqua 和 Sea Foam 只有 0.025），没选中的图层条（标签色和时间轴底色 62% 混合）和时间轴底色的对比 ≥ 1.35。
- 经典皮肤保持 AE 的实测值，不做这些检查（AE 的次要文字在面板上是 4.27:1）；需要更高对比度时打开“辅助功能颜色对比度”，它对所有皮肤都有效。

## 自定义皮肤

- **插件带来的皮肤** 排在预设后、自定义皮肤前，使用清单中的 `[[skin]]` 声明（见[插件清单](../plugins/manifest.md)），标识为 `market:<插件>/<皮肤>`。停用或卸载正在使用的皮肤会恢复经典外观，重新启用或安装后会恢复上次选择。想编辑颜色，可以先复制为自定义皮肤。
- **复制为自定义皮肤**：以当前选中的皮肤为底复制一份（名字“××副本”），可以改名，可以改四个关键颜色：强调色、背景颜色、文本颜色、当前时间指示器。改一个关键颜色时，同一族的颜色一起按同样的量（OKLab）移动，比如换背景会让所有面板、输入框、图层行一起变，层次关系不变；换强调色时按钮文字自动选白色或深色，按钮底色调到文字能达到 4.5:1。下面一行实时显示正文和次要文字的最低对比度，低于 AA 时提示。
- **导入皮肤… / 导出皮肤…**：纯配色或不带外部资源的皮肤导出单个 `.toml` 文件。带自绘图标或背景图时导出 `.zip`，其中 `skin.toml` 放在根目录。可以直接导入 ZIP，也能从带资源的文件夹选择 TOML。导出任何一套（包括预设）都可以当作起点手改全部颜色再导入；导入的文件成为新的自定义皮肤并选中。文件读不出或颜色写错（不是 `#rrggbb`）时提示原因。
- **细节**　选择自定义副本，改主色、圆角、间距、界面字号和面板不透明度。点“确定”保存，原预设保留。
- **边改边看**　最后导入并选中的皮肤会跟随源文件保存而更新。关闭首选项后每两秒检查一次，连续十分钟没有变化就停止。可以修改 TOML、引用的图标和背景，或直接替换 ZIP。文件不完整或校验失败时仍然显示上次有效的版本。开始在首选项里手动改这个副本后，外部修改不会覆盖它。
- **删除皮肤**：只有自定义皮肤能删，删了回到它来自的预设。
- 存放：首选项文件（用户配置目录的 `preferences.json`）里的 `appearance.custom_skins`，按 id（`custom-<n>`）存成 JSON；选中的皮肤是 `appearance.skin`。确认保存后，资源副本放在数据目录 `Skins/`，从原位置移走导入文件仍可使用。“重置所有首选项”不会删掉自定义皮肤。

## 截图

无窗口冒烟测试可以指定皮肤和缩放（`crates/bae-shell/src/headless.rs`）：

```
BAE_SMOKE_SKIN=nord BAE_SMOKE_SCALE=2 BAE_SMOKE_DEMO=1 \
  BAE_SMOKE_SCREENSHOT=/tmp/nord.bmp target/debug/bae --headless --smoke-test 12
```

加 `BAE_SMOKE_INVOKE=motion.comp.composition_settings`（对话框淡入要 90 帧左右）或 `BAE_SMOKE_INVOKE='app.settings{"page":"appearance"}'` 截对话框和首选项。

## 已知限制

- 查看器上的叠加（控制点、运动路径、参考线）是界面的一部分，灰色的部分会跟着皮肤变；彩色的（标签色、手柄蓝）不变。
- 少数代码里自己算的混合色（动画中间帧、悬停渐变）不一定精确落在皮肤的颜色上。
- 旧版颜色文件继续有效。新版文件的字段和图标限制见 [皮肤格式](../spec/skin-format.md)。
