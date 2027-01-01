# 界面皮肤文件 v2

**只含数据。** 一份 UTF-8 TOML，可带同目录的 `icons/` 和一张背景。市场沿用 API 1.1、`host = ">=0.2.18"`、`[[skin]]` 的 `id/name/file` 和 `market:<插件>/<皮肤>`。菜单、命令、键位、工程和合成画面不开放。新文件写 `skin_version = 2`，下表全可省。尺寸用界面点，括号为闭区间，斜线分隔的枚举首项为默认。

| 表 | 字段、当前默认值与范围 |
|---|---|
| 文件头、`[colors]`、`[labels]` | `name` 默认文件名，`name_zh` 回退 name，各 1–64 字。`base` 限内置预设，默认经典 `adobe`。按 `docs/ui/skins.md` 的 33 色、16 标签逐项继承，只收 `#RRGGBB`，用户标签优先。`light` 布尔，继承或按显式 panel 亮度 > 0.4。空样式保留经典三档亮度。 |
| `[shape]` | `radius`（0–16）缺省保留面板 0、控件 3、搜索及菜单 4、对话框 Mac 16 / Windows 8、胶囊半高。`border` 1（1–2），`divider` 4（2–8），`shadow` 弹窗 0、浮窗 24（0–32）。`density` standard/compact/roomy 对应 6×4、4×2、8×6。 |
| `[font]` | `family` system 或本机字体族名（≤64 字，缺字回系统），`size` 11.5（11–16），`small` 10.5（10–正文）。 |
| `[parts]` | 画法均缺省 classic。可选 `header` tinted、`tabs` accent/pill、`button` flat/outline、`slider` filled、`dropdown` flat、`switch` square。`header_fill`、`tab_ink` 默认面板色和原活动线色，可填十六进制色。`tab_height` 28（24–36），`tab_gap` 24（10–28），`tab_line` 1（1–3），`control_height` 常规 18、表单 20、对话框 24（18–32），`knob` 直径 13（8–16）。 |
| `[timeline]` | `row_height` 17（17–32），`bar` bevel/flat/outline，`bar_radius` 0（0–6），`bar_mix` 0.62（0.5–1）。`key` 默认 classic，键心 9，选中时外圈 15。自定义 split/diamond/dot 的 `key_size` 默认 13（7–15），保留插值及游走标记。`playhead` flag/triangle，`line` 1（1–3），`ruler` classic/compact，`label_spacing` 49.5（40–100）。 |
| `[icons]`、`[background]` | 按 `Icon::ALL` 的 179 个名字替换，如 `Selection = "icons/Selection.svg"`，未列用原图。`file` 无或 background.png / background.jpg，面板 `opacity` 1（0.8–1），`blur` 0（0–32 像素）。安装或更新时预模糊，低配禁背景及透明。主副视图四周保持不透明中性灰，画面、色块不换色。 |
| `[layout]`、`[motion]` | 默认不换布局。`left/center/right/bottom` 为面板 id 数组，按序放标签。`left_pct/right_pct/bottom_pct` 默认 20/20/32（两侧各 10–30，下方 15–50）。`toolbar` 按 `Group::ALL` 组名排列，遗漏按原序补。另问同意才开临时布局，不写回工作区。`enabled` true/false，`speed` 1（0.5–2），仅限界面过渡。 |

## 读入和检查

`bae-prefs` 的 `skin` 特性提供 `bae_prefs::skin::resolve_toml(&str) -> Result<ResolvedSkin, String>`。入口限制 256 KiB，先解析表，再通过 `resolve_table` 按版本补齐。语法、版本、字段、越界值、路径或引用不合法时返回错误。无版本的本地文件保留原来的读法和颜色错误提示。旧版只认识调色板，所以导出写全颜色及标签。

`colors` 和 `labels` 含全部 RGB 值。`extension.style` 为切换时绑定的部件参数，绘制时从 `theme::skin_style()` 取得。`extension.tables` 保留作者明确写下的表，用于导出和偏好保存。`issues` 列出补齐后发现的可读性问题，市场逐项拒绝，本地可继续改色。原样内置经典不参加上架。

`assets` 只含允许的相对文件名。读取器不碰磁盘，安装方须在包内验证资源，拒绝链接、目录逃逸、外部引用、脚本、视频和多帧图像。图标只用自制或获许可的静态纯色路径，单张最多 32 KiB。背景尺寸每边最多 4096 像素，文件最多 8 MiB。解包资源总共最多 16 MiB。

普通文字对比度至少 4.5，焦点和标记至少 3，禁用字至少 2 且弱于次要文字。标签间 OKLab 距离至少 0.05，图层条对底色至少 1.35。半透明面板还要检查背景的最差情况。

## 图标

文件名严格匹配图标名，例如 `[icons]` 下的 `Eye = "icons/Eye.svg"`。未指定的图标保留原图。安装检查和界面都用 `bae_prefs::skin::parse_icon(&[u8])`。根节点只需方形 `viewBox="0 0 16 16"`（边长 1–512），可写 SVG 的默认命名空间。只接受直接子元素 `path`，路径命令可用 M、L、H、V、Q、T、C、S、Z 和小写形式。填充默认 `currentColor`，描边默认 `none`，两者也可用 `#RRGGBB`。描边宽度默认为 1，可写 0.01 到边长的数字。每条路径最多 1024 段，每个图标展开后至多 32 层、4096 段。拒绝脚本、样式、链接、变换和动画。

```xml
<svg viewBox="0 0 16 16">
  <path d="M2 8L6 12L14 3" fill="none" stroke="currentColor" stroke-width="2"/>
</svg>
```
