# 工具 / Tools

Premiere 26.0.2.2 · Windows 11 x64 · 简体中文 · 2026-12-27。已测外观、13 个工具键的三种焦点、无标签上沿、两种选择轨道工具的选区与拖动。其他工具拖动待补。共 47 项。

101 至 105 覆盖 「pr:panel/tools」、「pr:menu/window.tools」。详见 [tools.json](tools.json)。

## 面板布局

无标题文字和面板菜单按钮。选择底板 #066CE7，选中图案白色，其余图案 #B0B0B0，面板 #1D1D1D，外沿 #000000。工具中心距 32。有分组的格子右下角带三角。没有常驻字号可量。

屏幕 3840 × 2160，系统缩放 150%。表中坐标和尺寸为物理像素除以 1.5，原点在各图左上角。窄窗表量的是可见边界。字号用字形的可见高度记录，没看清软件内部字号。

## 复测

| 编号 | 初态及操作 | 结果 | 宽 × 高（100%） | 本机图名 |
|---|---|---|---|---|
| PR-TOOLS-101 | 选择工具处于活动状态。工具列停靠在项目与时间轴之间。量取停靠区，含两侧黑边。 | 由上到下是选择、向前选择轨道、波纹编辑、剃刀、外滑、钢笔、矩形、对象蒙版、手形、文字、生成式扩展。最后一个只记录外观。 | 54 × 625.33 | tools.png |
| PR-TOOLS-102 | 单列工具栏。分别按住带三角的按钮 650 ms。 | 弹出七组。右键点工具栏空白处没有看到原生菜单。个别组中第二行被提示遮住，名称和键位合并参考键位表。 | 见长按分组 | 见下表 |
| PR-TOOLS-103 | 在停靠状态下，向右拖右边界 1427 物理像素（951.33）。 | 11 项变为一排，首个蓝底左上约 (24, 8)。右端留空，按钮间距没有按比例增加。 | 1005.33 × 625.33 | tools-wide.png |
| PR-TOOLS-104 | 从宽状态开始。拖分隔线使面板宽度为 320。 | 第一行排 9 项。文字和生成式扩展折到第二行，靠左对齐。 | 320 × 625.33 | tools-narrow.png |
| PR-TOOLS-105 | 从 320 宽开始。向左拖右边界 712 物理像素（474.67），松开。 | 停在宽 54，回到原来的一列。 | 54 × 625.33 | tools-min.png |

## 窄窗控件

| 控件或区域 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 选择底板 | 13.33 | 18 | 24.67 | 24.67 |
| 向前选择轨道 | 48.67 | 24 | 19.33 | 16.67 |
| 波纹编辑 | 80 | 23.33 | 19.33 | 17.33 |
| 剃刀 | 114 | 23.33 | 15.33 | 15.33 |
| 外滑 | 143.33 | 23.33 | 20.67 | 17.33 |
| 钢笔 | 177.33 | 22.67 | 16 | 16 |
| 矩形 | 209.33 | 23.33 | 18.67 | 17.33 |
| 对象蒙版 | 243.33 | 22.67 | 16.67 | 17.33 |
| 手形 | 274 | 22 | 18 | 18.67 |
| 文字 | 18.67 | 55.33 | 17.33 | 17.33 |
| 生成式扩展边框 | 46 | 50.67 | 23.33 | 23.33 |

## 长按分组

1. 第 2 行，向前选择轨道工具 A、向后选择轨道工具 Shift+A。图 tools-row-2.png
2. 第 3 行，波纹编辑工具 B、滚动编辑工具 N、比率拉伸工具 R、重新混合工具。图 tools-row-3.png
3. 第 5 行，外滑工具 Y、内滑工具 U。图 tools-row-5.png
4. 第 7 行，矩形工具、椭圆工具、多边形工具。图 tools-row-7.png
5. 第 8 行，对象蒙版工具、椭圆蒙版工具、矩形蒙版工具、钢笔蒙版工具。图 tools-row-8.png
6. 第 9 行，手形工具 H、缩放工具 Z。图 tools-row-9.png
7. 第 10 行，文字工具 T、垂直文字工具。图 tools-row-10.png

## 量尺与颜色

JSON 的每个 sample 按行列出亮字和控件的可见范围。相邻笔画可能合在一起，不能从中推断点击区域。色值取自界面显示。四个尺寸都在停靠状态量取，含黑边。此处最小指横向拖分隔线能达到的最窄值。

第 101 项的可见项和第 102 项的展开项对应的 pr:tool ID 逐个列在 JSON。工具清单所记 75 物理像素是去掉两侧黑边后的宽度。

## 旧规格核对

旧规格中的范围选择和对象选择在本机工具栏及默认命令表中都没见到。键位表也没有 Ctrl+Alt+G、Ctrl+Alt+O 两个默认绑定。对象蒙版工具在第 8 行，快捷键窗口把它列在未绑定项内。没有测其他系统和其他版本。

## 按键与面板焦点

同一条 25 fps 测试序列，指示器在第 50 帧。工具栏保持左侧单列。依次按下表顺序试键，每次按下后松开。第一轮点时间轴标签再开始，第二轮点节目监视器标签再开始。第二轮每次读到的焦点边框均在节目监视器。两轮得到的每张对应工具栏局部图逐像素相同。13 张局部图彼此不同，组内切换会换图案。只根据 #066CE7 实色像素量蓝底，外周抗锯齿不计入。工具栏仅截上面有按钮的部分。第三轮先切回选择工具，单击项目面板搜索框 (195,131)〔130,87.33〕，坐标相对浮窗客户区左上角。看到蓝色焦点框和插入符后再依次按键，期间不清空。最后完整输入为 vaAbnrcyuphzt，计数变为 0。按 Esc 后搜索清空，计数回到 7。下文工具位置相对停靠栏左上角。下文点位先给 150% 实测物理像素，〔〕内为 100% 像素。表格为 100% 像素。

### PR-TOOLS-106 选择工具 / V

「pr:panel/tools」、「pr:tool/selection」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为选择工具。按 V。

两轮都仍为选择工具，第 1 行蓝底。项目搜索框内追加 v，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 18.67 | 23.33 | 23.33 |

本机图名为 tools-key-selection.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-selection.png、tools-focus-program.png、tools-search-selection.png、project-key-selection.png、tools-search-project.png。

### PR-TOOLS-107 向前选择轨道工具 / A

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为选择工具。按 A。

两轮都改为向前选择轨道工具，第 2 行蓝底。项目搜索框内追加 a，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 50.67 | 23.33 | 23.33 |

本机图名为 tools-key-track-select-forward.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-track-select-forward.png、tools-search-track-select-forward.png、project-key-track-select-forward.png。

### PR-TOOLS-108 向后选择轨道工具 / Shift+A

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为向前选择轨道工具。按 Shift+A。

两轮都改为向后选择轨道工具，第 2 行蓝底。项目搜索框内追加 A，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 50.67 | 23.33 | 23.33 |

本机图名为 tools-key-track-select-backward.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-track-select-backward.png、tools-search-track-select-backward.png、project-key-track-select-backward.png。

### PR-TOOLS-109 波纹编辑工具 / B

「pr:panel/tools」、「pr:tool/ripple-edit」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为向后选择轨道工具。按 B。

两轮都改为波纹编辑工具，第 3 行蓝底。项目搜索框内追加 b，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 82.67 | 23.33 | 23.33 |

本机图名为 tools-key-ripple-edit.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-ripple-edit.png、tools-search-ripple-edit.png、project-key-ripple-edit.png。

### PR-TOOLS-110 滚动编辑工具 / N

「pr:panel/tools」、「pr:tool/rolling-edit」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为波纹编辑工具。按 N。

两轮都改为滚动编辑工具，第 3 行蓝底。项目搜索框内追加 n，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 82.67 | 23.33 | 23.33 |

本机图名为 tools-key-rolling-edit.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-rolling-edit.png、tools-search-rolling-edit.png、project-key-rolling-edit.png。

### PR-TOOLS-111 比率拉伸工具 / R

「pr:panel/tools」、「pr:tool/rate-stretch」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为滚动编辑工具。按 R。

两轮都改为比率拉伸工具，第 3 行蓝底。项目搜索框内追加 r，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 82.67 | 23.33 | 23.33 |

本机图名为 tools-key-rate-stretch.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-rate-stretch.png、tools-search-rate-stretch.png、project-key-rate-stretch.png。

### PR-TOOLS-112 剃刀工具 / C

「pr:panel/tools」、「pr:tool/razor」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为比率拉伸工具。按 C。

两轮都改为剃刀工具，第 4 行蓝底。项目搜索框内追加 c，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 114.67 | 23.33 | 23.33 |

本机图名为 tools-key-razor.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-razor.png、tools-search-razor.png、project-key-razor.png。

### PR-TOOLS-113 外滑工具 / Y

「pr:panel/tools」、「pr:tool/slip」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为剃刀工具。按 Y。

两轮都改为外滑工具，第 5 行蓝底。项目搜索框内追加 y，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 146.67 | 23.33 | 23.33 |

本机图名为 tools-key-slip.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-slip.png、tools-search-slip.png、project-key-slip.png。

### PR-TOOLS-114 内滑工具 / U

「pr:panel/tools」、「pr:tool/slide」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为外滑工具。按 U。

两轮都改为内滑工具，第 5 行蓝底。项目搜索框内追加 u，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 146.67 | 23.33 | 23.33 |

本机图名为 tools-key-slide.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-slide.png、tools-search-slide.png、project-key-slide.png。

### PR-TOOLS-115 钢笔工具 / P

「pr:panel/tools」、「pr:tool/pen」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为内滑工具。按 P。

两轮都改为钢笔工具，第 6 行蓝底。项目搜索框内追加 p，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 178.67 | 23.33 | 23.33 |

本机图名为 tools-key-pen.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-pen.png、tools-search-pen.png、project-key-pen.png。

### PR-TOOLS-116 手形工具 / H

「pr:panel/tools」、「pr:tool/hand」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为钢笔工具。按 H。

两轮都改为手形工具，第 9 行蓝底。项目搜索框内追加 h，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 274.67 | 23.33 | 23.33 |

本机图名为 tools-key-hand.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-hand.png、tools-search-hand.png、project-key-hand.png。

### PR-TOOLS-117 缩放工具 / Z

「pr:panel/tools」、「pr:tool/zoom」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为手形工具。按 Z。

两轮都改为缩放工具，第 9 行蓝底。项目搜索框内追加 z，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 274.67 | 23.33 | 23.33 |

本机图名为 tools-key-zoom.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-zoom.png、tools-search-zoom.png、project-key-zoom.png。

### PR-TOOLS-118 文字工具 / T

「pr:panel/tools」、「pr:tool/type」、「pr:panel/timeline」、「pr:panel/program-monitor」、「pr:panel/project」

前两轮当前工具为缩放工具。按 T。

两轮都改为文字工具，第 10 行蓝底。项目搜索框内追加 t，工具栏保持选择工具。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 蓝底 | 14 | 306.67 | 23.33 | 23.33 |

本机图名为 tools-key-type.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 tools-program-type.png、tools-search-type.png、project-key-type.png、tools-search-project-after.png。

### PR-TOOLS-119 字幕页没有字幕时点击灰色搜索区

「pr:panel/tools」、「pr:panel/text」、「pr:tool/selection」、「pr:tool/track-select-forward」

时间轴已撤销最后一条字幕轨。文本面板仍在字幕页，搜索区灰显。单击面板内 (141,118)〔94,78.67〕。先按 V，再按 A。

没有看见输入光标或搜索框的蓝色焦点环，未输入字母。V 后仍是选择工具，A 后切到向前选择轨道工具。只点搜索区不保证已进入文字输入。

本机图名为 tools-input-track-select-forward.png。尺寸 91 × 556〔60.67 × 370.67〕。

另见本机图 text-search-tools-start.png、tools-input-selection.png、text-key-selection.png、text-key-track-select-forward.png、text-search-tools-after.png。

## 无标签时的上沿

视频序列已打开。工具独立停靠在下半部，没有标签。面板外沿左上在屏幕 (742,1120)〔494.67,746.67〕。以该点为原点。下文点位先给 150% 实测物理像素，〔〕内为 100% 像素。表格为 100% 像素。

### PR-TOOLS-120 顶部静止和悬停

「pr:panel/tools」

宽 81〔54〕。焦点在别处。先移走指针。沿中线 x 40〔26.67〕从 y 2〔1.33〕往下移。在 7、15、22〔4.67、10、14.67〕各停约 0.8 秒。

顶端有 3〔2〕厚黑边 #000000。内部先是 24〔16〕高的整块 #1D1D1D，直到第一枚工具蓝底。没有看到单独的横条、圆点或凸起把手。三张悬停图和初始图逐像素一致。y 2〔1.33〕为上下调尺寸指针，y 4〔2.67〕已恢复普通箭头。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 黑色上沿 | 0 | 0 | 54 | 2 |
| 顶部空白 | 2 | 2 | 50 | 16 |

本机图名为 tools-b-top-idle.png。尺寸 81 × 110〔54 × 73.33〕。

另见本机图 tools-b-top-y7.png、tools-b-top-y15.png、tools-b-top-y22.png、tools-b-top-y32.png、tools-b-hover-strip.png。

### PR-TOOLS-121 有焦点时的上沿

「pr:panel/tools」

独立停靠，无标签。点顶部空白 (40,15)〔26.67,10〕 后移走指针，再停回原处约半秒。

焦点框顶部是 #4096F3，厚 1〔0.67〕。该蓝线沿两边继续向下，没有额外的把手。悬停前后截图一致。

| 控件 | x | y | 宽 | 高 |
|---|---:|---:|---:|---:|
| 焦点蓝线 | 2 | 2 | 50 | 0.67 |

本机图名为 tools-b-focus.png。尺寸 81 × 134〔54 × 89.33〕。

另见本机图 tools-b-focusover.png。

### PR-TOOLS-122 按住顶部空白下拖

「pr:panel/tools」

面板已经有焦点。在 (40,15)〔26.67,10〕 按住左键约 0.37 秒，下拖至 (40,50)〔26.67,33.33〕。先按 Esc 再松鼠标。

按住时截图与仅有焦点时一致。拖动途中没有看到独立把手、浮窗或者停靠预览。松手后面板仍在原位。此处未试拖出面板。

本机图名为 tools-b-topdown.png。尺寸 81 × 134〔54 × 89.33〕。

另见本机图 tools-b-grab.png、tools-b-release.png。

## 向前、向后选择轨道工具

时间轴有焦点。25 fps，四对链接音视频在 V1、A1 无缝排列。第 1 至 4 对的起点分别是 0、800、1600、2400，尾部边界为 3200。V1、A1 为目标，未锁定。V2 空。每次单击后播放头仍在 967，未写入序列入出点。位置以时间轴面板左上角为原点。两次切换工具前后均检查了工具栏选中行。下文点位先给 150% 实测物理像素，〔〕内为 100% 像素。表格为 100% 像素。

123 至 130 开着链接选择。131 至 138 点时间轴 (135,98)〔90,65.33〕 关掉链接选择，打开序列菜单核对勾已消失。测完点回，核对菜单恢复勾选。用 Shift+A 激活向后选择工具后先把组合键全部松开。文中 Shift 单击是之后另外按住的 Shift。

### PR-TOOLS-123 向前选择，点第二段画面

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

点空白取消选择，按 A。单击 (789,474)〔526,316〕。

有白框的段号为 V1 2、3、4，A1 2、3、4。第二段本身也在内。

本机图名为 timeline-b-fstv.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 tools-c-forward.png。

### PR-TOOLS-124 向前选择，点第三段声音

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 123 的白框。单击 (1161,592)〔774,394.67〕。

有白框的段号为 V1 3、4，A1 3、4。两轨的第二段都失去白框。

本机图名为 timeline-b-fsta.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-125 向前选择，Shift 点第二段画面

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 124 的白框。按住 Shift 单击 (789,474)〔526,316〕，再松开 Shift。

有白框的段号为 V1 2、3、4，A1 2、3、4。链接声音仍被一起选中。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-fstshift.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-126 向前选择，点 V2 空白

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 125 的白框。单击 (789,368)〔526,245.33〕。

有白框的段号为 V1 2、3、4，A1 2、3、4。V2 为空。这一次点空处前后相同，见关闭链接后换位置的对照。

本机图名为 timeline-b-fstempty.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-127 向后选择，点第三段画面

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

按 Shift+A 切到向后选择轨道工具，松开两个键。单击 (1161,474)〔774,316〕。

有白框的段号为 V1 1、2、3，A1 1、2、3。只留下第三对及其左边的片段。

本机图名为 timeline-b-bstv.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 tools-c-backward.png。

### PR-TOOLS-128 向后选择，点第二段声音

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 127 的白框。单击 (789,592)〔526,394.67〕。

有白框的段号为 V1 1、2，A1 1、2。两轨第三段均失去白框。

本机图名为 timeline-b-bsta.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-129 向后选择，Shift 点第三段声音

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 128 的白框。按住 Shift 单击 (1161,592)〔774,394.67〕，再松开 Shift。

有白框的段号为 V1 1、2、3，A1 1、2、3。链接画面也被选中。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-bstshift.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-130 向后选择，点 V2 空白

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 129 的白框。单击 (1161,368)〔774,245.33〕。

有白框的段号为 V1 1、2、3，A1 1、2、3。本次选区不变，点 V2 前后均只到第三段。

本机图名为 timeline-b-bstempty.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-131 向前选择，Shift 限在 V1

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

关闭链接选择，取消白框，按 A。按住 Shift 单击 (789,474)〔526,316〕，再松开 Shift。

有白框的段号为 V1 2、3、4，A1 无。声音轨没有白框。对照 125。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-fsolo.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-132 向前选择，普通单击 A1

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

仍关着链接选择，保留 131 的白框。单击 (1161,592)〔774,394.67〕。

有白框的段号为 V1 3、4，A1 3、4。两轨都从第三段开始选，第二段失去白框。

本机图名为 timeline-b-fsoloav.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-133 向前选择，Shift 点空轨

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 132 的白框。按住 Shift 单击 (789,368)〔526,245.33〕，再松开 Shift。

有白框的段号为 V1 无，A1 无。原白框全部消失。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-fsoloempty.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-134 向前选择，普通单击空轨

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

V2 为空，各轨没有白框。单击 (1161,368)〔774,245.33〕。

有白框的段号为 V1 3、4，A1 3、4。虽然按在空轨，V1、A1 都从第三段开始选。

本机图名为 timeline-b-fsoloemptyall.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-135 向后选择，Shift 限在 A1

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

按 Shift+A 切换为向后选择，松开两键。按住 Shift 单击 (1161,592)〔774,394.67〕，再松开 Shift。

有白框的段号为 V1 无，A1 1、2、3。只选中第三段声音及前面的声音。对照 129。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-bsolo.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-136 向后选择，普通单击 V1

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

仍关着链接选择，保留 135 的白框。单击 (789,474)〔526,316〕。

有白框的段号为 V1 1、2，A1 1、2。画面、声音均选到第二段。

本机图名为 timeline-b-bsoloav.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-137 向后选择，Shift 点空轨

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

保留 136 的白框。按住 Shift 单击 (1161,368)〔774,245.33〕，再松开 Shift。

有白框的段号为 V1 无，A1 无。原白框全部消失。按住 Shift 后指针改变，松开后恢复。

本机图名为 timeline-b-bsoloempty.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

### PR-TOOLS-138 向后选择，普通单击空轨

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」

V2 为空，各轨没有白框。单击 (789,368)〔526,245.33〕。

有白框的段号为 V1 1、2，A1 1、2。空轨上的横坐标决定两轨都选到第二段。点回链接选择，按 A 再按 V 恢复原工具，保存后四对片段和原始区间一致。

本机图名为 timeline-b-bsoloemptyall.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 tools-c-pointer.png。

## 选择轨道时拖动鼠标

时间轴面板为坐标原点。沿用 123 的四对链接片段，吸附、同步锁定、链接选择开，标尺每 800 帧约 360〔240〕像素。播放头固定在第 967 帧。每次都从原来的四对开始，向前工具在 V1 第二段 (789,474)〔526,316〕 按下，向后工具在 V1 第三段 (1161,474)〔774,316〕 按下。下文点位先给 150% 实测物理像素，〔〕内为 100% 像素。表格为 100% 像素。

### PR-TOOLS-139 把第二对及后面所有片段向右拖

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向前选择轨道工具。右移 23〔15.33〕像素，停一下。继续到总位移 45〔30〕像素，松开。

提示从 +00:00:02:03 到 +00:00:04:00。第一对不动，第 2 至 4 对均右移 100 帧，起点为 900、1700、2500。V1、A1 都空出 [800,900)，末端延长至 3300。第二至第四对白框保留，撤销后白框消失。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-fwdrag1.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-fwdrag1drag.png、timeline-b-fwdrag1to.png、timeline-b-fwdrag1undo.png。

### PR-TOOLS-140 拖动中按 Esc

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」

使用向前选择轨道工具。同方向拖到 45〔30〕像素。保持左键按下，按 Esc 再松鼠标。

还没松开鼠标时，指针已从拖动状态回到向前选轨状态。松手后四对区间不变，第二到第四对仍有白框。

本机图名为 timeline-b-fwcancel.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-fwcanceldrag.png、timeline-b-fwcancelto.png、timeline-b-fwcancelesc.png。

### PR-TOOLS-141 选区已经顶到序列起点

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」

使用向后选择轨道工具。向左拖 45〔30〕像素后松开。

前三对出现白框。第一对左端仍为 0，四对片段都没有移动。

本机图名为 timeline-b-bwdrag1.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-bwdrag1drag.png、timeline-b-bwdrag1to.png。

### PR-TOOLS-142 向前选择，拖动中切换 Shift

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向前选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Shift，继续向右拖到总位移 45〔30〕。松开 Shift，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住后提示回到 +00:00:00:00，预览回原位。松开后又能横移。最终提示 +00:00:06:17，第二段起点吸到 967。第二到第四对均右移 167 帧，第一对不动。末尾到 3367。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-fwshift.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-fwshiftdrag.png、timeline-b-fwshiftheld.png、timeline-b-fwshiftreleased.png、timeline-b-fwshiftundo.png。

### PR-TOOLS-143 向前选择，拖动中切换 Alt

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向前选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Alt，继续向右拖到总位移 45〔30〕。松开 Alt，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住时提示 +00:00:04:00。按下和松开时未测到指针变化。此处先松键，不能据此判断一直按到放下是否复制。最终提示 +00:00:06:17，第二段起点吸到 967。第二到第四对均右移 167 帧，第一对不动。末尾到 3367。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-fwalt.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-fwaltdrag.png、timeline-b-fwaltheld.png、timeline-b-fwaltreleased.png、timeline-b-fwaltundo.png。

### PR-TOOLS-144 向前选择，拖动中切换 Ctrl

「pr:panel/tools」、「pr:tool/track-select-forward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向前选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Ctrl，继续向右拖到总位移 45〔30〕。松开 Ctrl，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住时指针改变，插入位置出现竖虚线和多轨三角标，提示 +00:00:04:00。松键后指针和预览恢复普通拖动。最终提示 +00:00:06:17，第二段起点吸到 967。第二到第四对均右移 167 帧，第一对不动。末尾到 3367。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-fwctrl.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-fwctrldrag.png、timeline-b-fwctrlheld.png、timeline-b-fwctrlreleased.png、timeline-b-fwctrlundo.png。

### PR-TOOLS-145 向后选择，拖动中切换 Shift

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向后选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Shift，继续向右拖到总位移 45〔30〕。松开 Shift，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住后提示回到 +00:00:00:00，预览回原位。松开后又能横移。最终提示 +00:00:06:17，第二段起点吸到 967。前三对起点为 167、967、1767。第四对缩为 [2567,3200)，源入点变为 967。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-bwshift.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-bwshiftdrag.png、timeline-b-bwshiftheld.png、timeline-b-bwshiftreleased.png、timeline-b-bwshiftundo.png。

### PR-TOOLS-146 向后选择，拖动中切换 Alt

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向后选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Alt，继续向右拖到总位移 45〔30〕。松开 Alt，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住时提示 +00:00:04:00。按下和松开时未测到指针变化。此处先松键，不能据此判断一直按到放下是否复制。最终提示 +00:00:06:17，第二段起点吸到 967。前三对起点为 167、967、1767。第四对缩为 [2567,3200)，源入点变为 967。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-bwalt.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-bwaltdrag.png、timeline-b-bwaltheld.png、timeline-b-bwaltreleased.png、timeline-b-bwaltundo.png。

### PR-TOOLS-147 向后选择，拖动中切换 Ctrl

「pr:panel/tools」、「pr:tool/track-select-backward」、「pr:panel/timeline」、「pr:menu/sequence.linked-selection」、「pr:menu/sequence.snap-in-timeline」、「pr:menu/edit.undo」

使用向后选择轨道工具。先向右拖 23〔15.33〕像素，再按住 Ctrl，继续向右拖到总位移 45〔30〕。松开 Ctrl，继续到 63〔42〕后松开鼠标。

按修饰键前提示 +00:00:02:03。按住时指针改变，插入位置出现竖虚线和多轨三角标，提示 +00:00:04:00。松键后指针和预览恢复普通拖动。最终提示 +00:00:06:17，第二段起点吸到 967。前三对起点为 167、967、1767。第四对缩为 [2567,3200)，源入点变为 967。编辑菜单写撤消。Ctrl+Z 一次恢复。

本机图名为 timeline-b-bwctrl.png。尺寸 1945 × 938〔1296.67 × 625.33〕。

另见本机图 timeline-b-bwctrldrag.png、timeline-b-bwctrlheld.png、timeline-b-bwctrlreleased.png、timeline-b-bwctrlundo.png。
