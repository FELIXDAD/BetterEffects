# 图表类型（Graph Type）

Illustrator 2026 30.1.0（136R） · Windows 11 专业版 26200 x64 · 简体中文 · 3840 × 2160，150% · 2026-12-27

原表 9 条双击入口。新增 18 条输入记录和 3 次启用线宽。九个首屏及可编辑的首屏数值框已测。数值轴、类别轴的下拉和保存行为未测。数据表另见图表数据。

- 实机在单画板 RGB 文档中双击。高级工具栏双列停靠在左边。先切到目标工具，确认高亮，再在同一按钮连续单击两次，间隔约 70 ms。模态选项用 Esc 退出。
- 以下位置和大小都是系统显示缩放 100% 的 px，用 150% 实测值除以 1.5。双击点相对应用窗口左上角。对话框内部坐标相对系统窗口外接框，含透明边缘。画布显示 47.06%，只影响画布。
- 记录的是这次打开时的初值，保留本机原有设置。工具关闭后没有提交参数。清单提供工具 ID 和槽位，开窗结果来自实机。

[逐条数据](graph-type.json) 中的坐标按左、上、宽、高排列。

## 工具栏双击结果

| 编号 | 工具 | 起始选择 | 双击位置 | 结果 | 清单 ID |
|---|---|---|---|---|---|
| AI-DBL-075 | 柱形图 | 未选对象 | 25.33, 366.67 | 图表类型，第 1 格高亮。数值轴在左侧。列宽 90%，簇宽度 80%。 | `ai:tool/Adobe Column Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-076 | 堆积柱形图 | 未选对象 | 25.33, 366.67 | 图表类型，第 2 格高亮。数值轴在左侧。列宽 90%，簇宽度 80%。 | `ai:tool/Adobe Stacked Column Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-077 | 条形图 | 未选对象 | 25.33, 366.67 | 图表类型，第 3 格高亮。数值轴在下侧。条形宽度 90%，簇宽度 80%。 | `ai:tool/Adobe Bar Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-078 | 堆积条形图 | 未选对象 | 25.33, 366.67 | 图表类型，第 4 格高亮。数值轴在下侧。条形宽度 90%，簇宽度 80%。 | `ai:tool/Adobe Stacked Bar Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-079 | 折线图 | 未选对象 | 25.33, 366.67 | 图表类型，第 5 格高亮。数值轴在左侧。标记数据点、连接数据点已勾选。线段边到边跨 X 轴、绘制填充线未勾选。线宽 3 pt 灰显。 | `ai:tool/Adobe Line Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-080 | 面积图 | 未选对象 | 25.33, 366.67 | 图表类型，第 6 格高亮。数值轴在左侧。选项区只有提示。 | `ai:tool/Adobe Area Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-081 | 散点图 | 未选对象 | 25.33, 366.67 | 图表类型，第 7 格高亮。数值轴在左侧。标记数据点、连接数据点已勾选。没有跨 X 轴开关。绘制填充线未勾选，线宽 3 pt 灰显。 | `ai:tool/Adobe Scatter Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-082 | 饼图 | 未选对象 | 25.33, 366.67 | 图表类型，第 8 格高亮。图表选项下拉框灰显，数值轴和两项前后顺序开关消失。图例为标准图例，排序为无，位置为比例。 | `ai:tool/Adobe Pie Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |
| AI-DBL-083 | 雷达图 | 未选对象 | 25.33, 366.67 | 图表类型，第 9 格高亮。数值轴一栏改为每侧都有轴的说明。选项区与折线图相同。 | `ai:tool/Adobe Radar Graph Tool`、`ai:menu/Adobe Advanced Toolbar Menu` |

## 共同布局

九个窗口的外接框均为 528.67 × 501.33。顶端是浅色系统标题，内容底色 #323232。图表类型选择栏有九个按钮，按上表顺序排列。切换类型时，样式和选项区保持原位置。

| 控件 | 左、上、宽、高 (px) | 初值 |
|---|---|---|
| 顶部下拉框 | 32, 52, 90, 21.33 | 图表选项，饼图灰显 |
| 类型框 | 32.67, 90, 463.33, 90 | 标题压在上边线 |
| 第一个类型按钮 | 110, 108, 29.33, 26 | 后续每格水平间距约 35，按入口高亮 |
| 数值轴 (X) | 233.33, 144, 134, 21.33 | 位置随类型变化，见上表 |
| 样式框 | 32.67, 202, 463.33, 72.67 | 两列两行 |
| 添加投影 (D) | 43.33, 221.33, 12, 12 | 未勾选 |
| 在顶部添加图例 (L) | 43.33, 246, 12, 12 | 未勾选 |
| 第一行在前 (R) | 264.67, 221.33, 12, 12 | 未勾选，饼图不显示 |
| 第一列在前 (C) | 264.67, 246, 12, 12 | 勾选，饼图不显示 |
| 选项框 | 32.67, 297.33, 463.33, 103.33 | 见下表 |
| 确定 | 317.33, 438, 92, 26 | 默认按钮 |
| 取消 | 414, 438, 92.67, 26 | 常规描边 |

## 下部选项区

| 适用类型 | 控件 | 左、上、宽、高 (px) |
|---|---|---|
| 柱形和条形，含堆积 | 列宽或条形宽度 | 127.33, 324.67, 64.67, 20 |
| 同上 | 簇宽度 | 127.33, 355.33, 64.67, 20 |
| 折线、散点、雷达 | 标记数据点 | 43.33, 316, 12, 12 |
| 同上 | 连接数据点 | 264.67, 316, 12, 12 |
| 仅折线、雷达 | 线段边到边跨 X 轴 | 43.33, 341.33, 12, 12 |
| 折线、散点、雷达 | 绘制填充线 | 264.67, 341.33, 12, 12 |
| 同上 | 线宽 | 263.33, 365.33, 65.33, 20.67 |
| 饼图 | 图例 | 101.33, 324.67, 90, 20 |
| 饼图 | 排序 | 260.67, 324.67, 76.67, 20 |
| 饼图 | 位置 | 101.33, 355.33, 68, 20.67 |

单测柱形图。在列宽和簇宽度两框分别全选后键入 99999，按 Tab，两个框都变成 1000%。分别全选后键入 -99，按 Tab，两框都回到 1%。关闭前按 Esc，没有提交更改。

标签可见字高约 12。普通数字框底色 #262626，灰显框 #393939。相邻分组的上边线和上一框下边线间距约 22。

## 本机截图和文本框

截图名与双击工具对应，不随文档发布。下列矩形只含原生文本编辑区，不含包围它的框线、单位标签或下拉按钮。没有读到原生框的位置用横线表示。

| 入口 | 截图名 | 宽 × 高 | 原生字号高度 | 文本编辑区 |
|---|---|---|---|---|
| 柱形图 | tool-column-graph.png | 528.67 × 501.33 | 13.33 | (130.67, 326, 58.67, 16)、(130.67, 357.33, 58.67, 15.33) |
| 堆积柱形图 | tool-stacked-column-graph.png | 528.67 × 501.33 | 13.33 | (130.67, 326, 58.67, 16)、(130.67, 357.33, 58.67, 15.33) |
| 条形图 | tool-bar-graph.png | 528.67 × 501.33 | 13.33 | (130.67, 326, 58.67, 16)、(130.67, 357.33, 58.67, 15.33) |
| 堆积条形图 | tool-stacked-bar-graph.png | 528.67 × 501.33 | 13.33 | (130.67, 326, 58.67, 16)、(130.67, 357.33, 58.67, 15.33) |
| 折线图 | tool-line-graph.png | 528.67 × 501.33 | 13.33 | (266.67, 367.33, 58.67, 15.33) |
| 面积图 | tool-area-graph.png | 528.67 × 501.33 | — | — |
| 散点图 | tool-scatter-graph.png | 528.67 × 501.33 | 13.33 | (266.67, 367.33, 58.67, 15.33) |
| 饼图 | tool-pie-graph.png | 528.67 × 501.33 | — | — |
| 雷达图 | tool-radar-graph.png | 528.67 × 501.33 | 13.33 | (266.67, 367.33, 58.67, 15.33) |

## 键入越界值后按 Tab

堆积柱形、条形和堆积条形的输入前图沿用首轮完整截图。首次准备测折线图时，窗口仍高亮第 4 格堆积条形图，原因没看清。按实际高亮按钮进入第 5 格才读到线宽 3 pt。三张线宽截图取自类型核对后，双击点只用于打开图表窗口。

本组另用单列高级工具栏。画布 47.06%，未选图稿。切到目标工具后双击同一按钮。下表双击点相对主窗，字段点击点相对选项窗左上角。两者均为系统 100% 的 px，由 150% 实测值除以 1.5。英文为对照译名。

依次点入各框，核对文本框焦点，按 Ctrl+A 后输入，不带单位。失焦前读回键入的全部字符，再按 Tab 读回显示值。各框先试正数，再试负数。未弹出提示。最后按 Esc 取消整个窗口。结果适用于本次失焦，不推断提交后精度。

堆积柱形、条形、堆积条形的两框都在 1% 至 1000% 之间，与柱形一致。折线、散点和雷达的线宽原为 3 pt，勾选绘制填充线后可编辑，输入越界回到 0 或 100 pt。面积和饼图的图表选项页未见数值输入框。

| 工具 | 双击点 | 输入前截图 | 最后一次 Tab 后截图 |
|---|---|---|---|
| 堆积柱形图 | 24, 688 | tool-stacked-column-graph.png | tool-stacked-column-graph-input-after.png |
| 条形图 | 24, 688 | tool-bar-graph.png | tool-bar-graph-input-after.png |
| 堆积条形图 | 24, 688 | tool-stacked-bar-graph.png | tool-stacked-bar-graph-input-after.png |
| 折线图 | 24, 688 | tool-line-graph-input-confirmed.png | tool-line-graph-input-after.png |
| 散点图 | 24, 688 | tool-scatter-graph-input-confirmed.png | tool-scatter-graph-input-after.png |
| 雷达图 | 24, 688 | tool-radar-graph-input-confirmed.png | tool-radar-graph-input-after.png |

| 工具 | 字段 | 点击点 | 打开时 | 输入 99999 后 | 输入 −99999 后 |
|---|---|---|---|---|---|
| 堆积柱形图 | 列宽 / Column Width | 160, 334 | 90% | 1000% | 1% |
| 堆积柱形图 | 簇宽度 / Cluster Width | 160, 364.67 | 80% | 1000% | 1% |
| 条形图 | 条形宽度 / Bar Width | 160, 334 | 90% | 1000% | 1% |
| 条形图 | 簇宽度 / Cluster Width | 160, 364.67 | 80% | 1000% | 1% |
| 堆积条形图 | 条形宽度 / Bar Width | 160, 334 | 90% | 1000% | 1% |
| 堆积条形图 | 簇宽度 / Cluster Width | 160, 364.67 | 80% | 1000% | 1% |
| 折线图 | 线宽 / Line Weight | 296, 374.67 | 3 pt | 100 pt | 0 pt |
| 散点图 | 线宽 / Line Weight | 296, 374.67 | 3 pt | 100 pt | 0 pt |
| 雷达图 | 线宽 / Line Weight | 296, 374.67 | 3 pt | 100 pt | 0 pt |

| 编号 | 工具 | 按键前 | 操作 | 结果 | 清单 ID |
|---|---|---|---|---|---|
| AI-GRAPHINPUT-001 | 堆积柱形图 | 列宽 90% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Stacked Column Graph Tool` |
| AI-GRAPHINPUT-002 | 堆积柱形图 | 列宽 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Stacked Column Graph Tool` |
| AI-GRAPHINPUT-003 | 堆积柱形图 | 簇宽度 80% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Stacked Column Graph Tool` |
| AI-GRAPHINPUT-004 | 堆积柱形图 | 簇宽度 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Stacked Column Graph Tool` |
| AI-GRAPHINPUT-005 | 条形图 | 条形宽度 90% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Bar Graph Tool` |
| AI-GRAPHINPUT-006 | 条形图 | 条形宽度 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Bar Graph Tool` |
| AI-GRAPHINPUT-007 | 条形图 | 簇宽度 80% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Bar Graph Tool` |
| AI-GRAPHINPUT-008 | 条形图 | 簇宽度 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Bar Graph Tool` |
| AI-GRAPHINPUT-009 | 堆积条形图 | 条形宽度 90% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Stacked Bar Graph Tool` |
| AI-GRAPHINPUT-010 | 堆积条形图 | 条形宽度 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Stacked Bar Graph Tool` |
| AI-GRAPHINPUT-011 | 堆积条形图 | 簇宽度 80% | 全选，输入 99999，按 Tab | 1000% | `ai:tool/Adobe Stacked Bar Graph Tool` |
| AI-GRAPHINPUT-012 | 堆积条形图 | 簇宽度 1000% | 全选，输入 -99999，按 Tab | 1% | `ai:tool/Adobe Stacked Bar Graph Tool` |
| AI-GRAPHINPUT-013 | 折线图 | 线宽 3 pt | 全选，输入 99999，按 Tab | 100 pt | `ai:tool/Adobe Line Graph Tool` |
| AI-GRAPHINPUT-014 | 折线图 | 线宽 100 pt | 全选，输入 -99999，按 Tab | 0 pt | `ai:tool/Adobe Line Graph Tool` |
| AI-GRAPHINPUT-015 | 散点图 | 线宽 3 pt | 全选，输入 99999，按 Tab | 100 pt | `ai:tool/Adobe Scatter Graph Tool` |
| AI-GRAPHINPUT-016 | 散点图 | 线宽 100 pt | 全选，输入 -99999，按 Tab | 0 pt | `ai:tool/Adobe Scatter Graph Tool` |
| AI-GRAPHINPUT-017 | 雷达图 | 线宽 3 pt | 全选，输入 99999，按 Tab | 100 pt | `ai:tool/Adobe Radar Graph Tool` |
| AI-GRAPHINPUT-018 | 雷达图 | 线宽 100 pt | 全选，输入 -99999，按 Tab | 0 pt | `ai:tool/Adobe Radar Graph Tool` |

### 启用线宽

先勾选绘制填充线，再试线宽的正负极值。点击点相对对话框外框。

| 编号 | 工具 | 起始状态 | 操作 | 结果 | 本机截图 | 清单 ID |
|---|---|---|---|---|---|---|
| AI-GRAPHENABLE-001 | 折线图 | 第 4 格高亮，点类型栏 (264, 120.67) 切到第 5 格。未选绘制填充线，线宽框灰显 | 点绘制填充线 / Draw Filled Lines (270, 346.67) | 线宽框可编辑，仍显示 3 pt。 | tool-line-graph-input-line-active.png | `ai:tool/Adobe Line Graph Tool` |
| AI-GRAPHENABLE-002 | 散点图 | 打开后已高亮第 7 格。未选绘制填充线，线宽框灰显 | 点绘制填充线 / Draw Filled Lines (270, 346.67) | 线宽框可编辑，仍显示 3 pt。 | tool-scatter-graph-input-line-active.png | `ai:tool/Adobe Scatter Graph Tool` |
| AI-GRAPHENABLE-003 | 雷达图 | 打开后已高亮第 9 格。未选绘制填充线，线宽框灰显 | 点绘制填充线 / Draw Filled Lines (270, 346.67) | 线宽框可编辑，仍显示 3 pt。 | tool-radar-graph-input-line-active.png | `ai:tool/Adobe Radar Graph Tool` |
