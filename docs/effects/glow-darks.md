# BCC+ Glow Darks：由 BAE 自己的显卡算法绘制

2026-12-29，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BCC+ Glow Darks（`BCC_GLOWDARKS`）。

装了 BCC+ Glow Darks 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待插件进程初始化与帧回读。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

在预乘 RGBA 空间内依次完成暗部遮罩提取、可分离二阶指数金字塔模糊与合成：

1. 暗部遮罩（`Matte`）：
   - 按 Rec.601 亮度 `L = 0.299 R + 0.587 G + 0.114 B`（预乘 RGB）计算距 `Position / 100` 的归一化距离 `t = clamp(|L - Position/100| / ((Range/100) × 4/3), 0, 1)`，经平滑步进曲线得到遮罩 `m = 1 - t² (3 - 2t)`。
   - 当 `Matte > Blur > 0` 时，先对遮罩执行相同的二阶指数金字塔模糊。
   - 当 `View = Matte` 时，直接将遮罩输出为不透明灰度图（并按 `Mix with Original` 混合）。
2. 暗部模糊（`Glow > Blur X / Blur Y / Blur - Gang`）：
   - 对遮罩加权后的暗部层 `dark = src_premul × m`（RGB 与 Alpha 同乘遮罩）按各向异性特征尺度 `τ = Blur × (图层高度 / 1080) / √(2π)` 执行可分离二阶因果+反因果指数核卷积，解析脉冲响应为 `h₂[k] ∝ ((1 + a²)/(1 - a²) + |k|) · a^|k|`（`a = exp(-1/τ)`），边缘重复延拓（clamp-to-edge）。
   - 当 `τ > 5.2` 像素时，先经 2 的幂次方盒式降采样金字塔（首层与暗部提取融合，且每层在图层边界外保留 1 像素精确边界延拓以确保边缘与任意分块 ROI 一致）将核半径控制在 44 抽头以内，再通过工作组共享内存完成水平/垂直 1D 卷积（`conv_h`、`conv_v`）。
3. 合成（`View = Output`）：
   - 全分辨率合成着色器（`compose`）对模糊暗部层做双线性采样，按 `Amount` 计算有效遮罩 `ba = clamp(blur_dark.a × amt, 0, 1)`、输出透明度 `ga = ba + src.a × (1 - ba)` 及直接色 `glow_straight = blur_dark.rgb × amt + src_straight × (1 - ba)`，预乘后按 `Mix with Original` 与原图线性混合。8 位与 16 位按标准量化裁切，32 位浮点保留大于 1 的高亮值。

## 和原插件的差别

在 8 位和 32 位浮点下，使用 20 组离线合成测试图（512×512，涵盖 `spots` 暗块/亮块及各向异性 `Blur X=100, Blur Y=20`、`photo_like` 的 `Amount=10/30/100`、`Mix with Original=50`、透明渐隐边缘、32 位浮点 HDR 1.8，以及 `Matte Position/Range/Blur` 在 `View=Matte` 与 `View=Output` 下的对照）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） | 最差 99% 像素差 | 最差最大像素差 |
|---|---:|---:|---:|---:|
| 8 位（13 组，`Rgba16Float`） | 0.099 | 0.156 | 1.01 | 1.92 |
| 32 位浮点（7 组，`Rgba32Float`） | 0.044 | 0.065 | 0.30 | 0.46 |
| 常用配置（`Amount=10/30`，8 位 / 32 位，4 组） | 0.063–0.113 | 0.113 | 1.00 | 1.61 |

## 速度

4K（3840×2160）单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，不含原插件约 1.19 秒冷启动与 538 MiB 内存 / 100 MiB 显存常驻占用）：

| 配置 | 原插件（`.aex`） | BAE 显卡算法（16f / 32f） |
|---|---:|---:|
| 默认模糊（`Amount=30, Blur=100`） | 26.1 / 73.2 毫秒/帧 | 0.67 / 1.82 毫秒/帧 |
| 开启遮罩模糊（`Amount=100, Blur=100, Matte Blur=20`） | — | 1.21 / 4.07 毫秒/帧 |
| 极小半径全分辨率路径（`Amount=100, Blur=5`） | — | 4.41 / 7.02 毫秒/帧 |

## 参数与回退

按参数名和分组匹配，菜单按选项文字匹配，仅依据已安装插件声明的参数建立判定表，工程中残留的旧版无效参数 ID 不会触发误回退。关闭的子组参数（如关闭 `Compare Mode` 时的 Wipe/Right Offset、关闭 `PixelChooser` 时的 Mask/Gradient/Matte 子项）以及 `GPU Rendering` 选项均被忽略。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `PixelChooser` 不为 `Off`，或 `View Mask / Matte` 打开
- `Mocha Project Data` 偏离默认值
- `Premultiplied` 取消勾选
- `Compare Mode` 不为 `Off`
- `View` 为除 `Output`、`Matte` 以外的选项
- `Color Correct` 分组下任意滑块（Hue、Saturation、Brightness、Contrast、Gamma、Temperature、Cyan/Magenta、Red、Green、Blue）不为 0
- 其余已安装插件声明但未识别的参数偏离初始值

代码在 `crates/bae-effects/src/effects/glow_darks/`。
