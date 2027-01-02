# 用扩展提供预设、语言包和 Agent 技能

从 BAE 0.2.18 开始，文件条目和 Agent 技能使用清单 API 1.2。它们沿用[插件市场](market.md)的检查、安装和更新。文件条目没有脚本入口，也不用申请工程写入权限。安装或启用后可以在下表的位置选用，停用或卸载后从列表撤下。

## 从一个例子开始

在仓库根目录运行 `python3 plugins/examples/data/make.py examples-out`。请用一个新的输出目录。它会生成 14 个相互独立的扩展，每种各一个，可以分别检查、安装和移除。下面是合成预设的完整 `bae-plugin.toml`。

```toml
schema_version = 1

[plugin]
id = "org.example.data-composition-preset"
version = "1.0.0"
name = "Studio composition-preset"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"

[[data]]
id = "studio"
name = "Square 25"
kind = "composition-preset"
file = "studio.json"
```

同目录的 `studio.json` 内容为 `{"width":1080,"height":1080,"fps":25,"pixel_aspect":1}`。把中文名放进 `locales/zh-CN.toml`。

```toml
[data.studio]
name = "方形 25"
```

运行 `bae plugin info examples-out/composition-preset --json` 检查，再运行 `bae plugin install examples-out/composition-preset`。在合成设置的预设里选择“方形 25”。用完运行 `bae plugin remove org.example.data-composition-preset`。

每个包最多有 256 个 `[[data]]`。每项都要写 `id`、`name`、`kind` 和 `file`，还可以写 `description` 和市场分类 `category`。编号以小写字母开头，之后只用小写字母、数字、连字符和下划线，最多 64 字节，包内不能重复。名字为 1 到 128 个可打印字符。路径从包内根目录起算，用 `/` 分隔，不可越出包。文本用 UTF-8。上架检查和 BAE 安装都用同一个读取器，缺文件、后缀不符、超过限制或内容有误时，按报错的文件名修正后再交。

## 每种文件的写法

下表每一行都是上例中 `kind` 和 `file` 的一种组合。点击[样例生成器](../../plugins/examples/data/make.py)可查看每种文件的完整内容。没有另写大小的文件限 256 KiB。

| `kind` | `file` | 装好以后 | 文件内容和限制 |
| --- | --- | --- | --- |
| `workspace` | `studio.json` | 窗口 › 工作区 | BAE 停靠布局的 `root`。`frame` 有编号 `id`、面板 `tabs`、从 0 数的 `active`。`split` 有 `axis`、2 到 64 个 `children` 和一一对应的正权重 `sizes`。面板最多 128 个，不重复，不含浮窗和关闭的面板。 |
| `keymap` | `studio.txt` 或 `studio.json` | 键盘快捷键 › 预设 | BAE 快捷键方案 JSON。`kind` 为 `bae-keyboard-shortcuts`，`version` 为 1，`keymap` 为 `ae`，用 `add` 或 `remove` 记录变化。只接受不带参数的动作。 |
| `composition-preset` | `studio.json` | 合成设置 › 预设 | `width` 和 `height` 各 1 到 30000 像素，`fps` 每秒 1 到 999 帧，`pixel_aspect` 为 0.01 到 100。 |
| `output-preset` | `studio.json` | 渲染队列 › 输出模块模板 | BAE 输出模块模板。`format` 写内置格式名，如 `png`。`alpha` 是布尔值，`mbps` 为 0.01 到 10000 兆比特每秒。 |
| `brush` | `studio.json` | 画笔 | `diameter` 为 1 到 2500 像素，`angle` 以度为单位。`roundness` 为 1 到 100%，`hardness` 和 `minimum_size` 为 0 到 100%，`spacing` 为 1 到 1000%。`dynamics` 填五个 0 到 4 的整数，0 表示关闭。 |
| `lut` | `studio.cube`、`.spi1d` 或 `.spi3d` | 效果控件 › 应用颜色 LUT | 菜单首项“选择文件…”可打开本地颜色表。下面列出已安装的颜色表，选中时把数据写入工程。最多 16 MiB。 |
| `essential-graphics` | `studio.mogrt` | 效果和预设 | 导入内含 `.aegraphic` 及其顶层 `.aep` 的模板。作为合成导入当前工程，保留独立副本。一次导入可一步撤销。整包压缩前后各不超过 30,000,000 字节，收集的工程不超过 4096 项、30,000,000 字节。 |
| `language` | `studio.json` | 首选项 › 外观 › 语言 | `category` 必填语言代码，如 `it`。JSON 的键是英文原文，值是译文。缺译文显示英文，`{n}` 等占位符的名字和个数必须相同。暂不收从右到左的文字，也不覆盖 `en`、`zh-CN`。最多 20000 条、1 MiB。 |
| `plugin-names` | `studio.json` | 效果控件 › 参数名称 | 用个人效果词库的 `bae-personal-effect-labels` 格式，版本 1。按 `matchName`、参数编号及原文匹配。只翻参数和说明，厂商和插件名不变。个人词条优先，可以关闭翻译。最多 1 MiB。 |
| `easing` | `studio.json` | 关键帧辅助，或在图表编辑器右键单击缓动按钮 | 依次填写进入、离开两个对象。`speed` 是每秒变化的属性值，绝对值不超过十亿，`influence` 为 0.1 到 100%。 |
| `expression` | `studio.txt` | 表达式语言菜单 › 已安装的表达式 | 表达式正文。安装只检查语法，选用时插入文本。 |
| `text-style` | `studio.json` | 字符面板 › 文字样式 | 至少写一个字符或段落字段，见下节。 |
| `palette` | `studio.json` | 拾色器和渐变编辑器 | `stops` 放 2 到 32 个 `[位置, 红, 绿, 蓝]`，各数均为 0 到 1，位置严格递增。`radial` 为 `true` 表示径向渐变，默认线性。 |

工作区和快捷键方案按扩展独立登记。停用正在使用的方案会退回原来的选择，用户修改过的内容保留在个人方案里。

缓动、表达式、文字样式、LUT 和渐变配色菜单中的已安装条目超过 12 个时，可滚动列表，按名称或分类搜索，按回车选中第一项。

## 文字样式

以下示例为标题添加描边，向上移动基线 2 像素，略微压窄字符。

```json
{"stroke":true,"stroke_color":[0.1,0.2,0.7,1],"stroke_width":3,"leading":52,"baseline_shift":2,"horizontal_scale":90,"vertical_scale":100,"all_caps":true}
```

只写要改的字段。布尔开关用 `true` 或 `false`，枚举值使用小写和下划线。

- 字体和行距用 `font`（PostScript 名）、`font_size`（0.1 到 1296 像素）、`leading`（非负像素）和 `auto_leading`。字距 `tracking`、`kerning`、`first_kerning` 用千分之一字宽，`tracking` 绝对值不超过 10000。`auto_kern` 可填 `metrics`、`optical`、`none`。
- `baseline_shift` 用像素。`baseline_option` 可填 `normal`、`superscript`、`subscript`。另可指定 `baseline_direction`。`horizontal_scale`、`vertical_scale` 为 1 到 10000%，`tsume` 为 0 到 100%。
- `fill_color` 和 `stroke_color` 用 RGBA 四个 0 到 1 的数。`stroke_width` 用非负像素。可设置 `fill`、`stroke`、`stroke_over_fill`、`swap_fill_and_stroke`、`fill_and_stroke` 和 `line_join`。
- 字符开关有 `faux_bold`、`faux_italic`、`all_caps`、`small_caps`、`ligatures`、`hindi_digits` 和 `no_break`。
- 段落对齐 `justification` 可填 `left`、`center`、`right`、`justify_last_left`、`justify_last_center`、`justify_last_right`、`justify_all`。缩进和间距 `left_indent`、`right_indent`、`first_line_indent`、`space_before`、`space_after` 用像素。另有 `hanging_punctuation`、`top_leading`、`every_line` 和 `right_to_left`。
- 段落文本框可设置 `box_align`、`first_baseline`、`box_inset`、`first_baseline_min`，后两项用非负像素。`reset_character`、`reset_paragraph` 可在应用前重置字符或段落样式。

## 让 Agent 调用脚本

在 `[[command]]` 中加 `agent`。每条技能对应一个脚本导出函数和一个 JSON Schema。以下内容接在上面的 `[plugin]` 后面，删除原例的 `[[data]]`，把插件编号改为 `org.example.tools`。

```toml
[permissions]
project = "read"

[script]
entry = "main.js"

[[command]]
id = "count"
name = "Count"
implementation = "script"
entry = "count"
schema = "input.json"
agent = "read"
```

中文命令名放在 `locales/zh-CN.toml` 的 `[command.count]` 下，例如 `name = "统计条目数"`。

在 `main.js` 里写 `export function count() { return { items: app.project.numItems }; }`，在 `input.json` 里写 `{"type":"object","properties":{},"additionalProperties":false}`。参数是一个 JSON 对象，`required` 中列的名字都要在 `properties` 中定义。Schema 最多 256 KiB。函数返回 JSON 值。

BAE 命令名为 `plugin.org.example.tools.count`，MCP 工具名为 `plugin_org_example_tools_count`。含前缀的命令名最多 64 字节，技能编号里不使用下划线。

- `agent = "read"` 直接读取当前工程和正在预览的改动，不建副本，不写入，即使包里还有写入技能也一样。
- `agent = "write"` 同时需要 `[permissions]` 下的 `project = "write"` 和调用方的写权限。一次成功调用可以一步撤销。越权或执行失败时不写入工程。
- 两类命令每次调用都限 10 秒，脚本堆最多 64 MiB。用样例里的 `agent-skill` 可以同时试读写两种命令。

格式插件和连接外部程序的扩展需要额外的运行能力，留到以后开放。
