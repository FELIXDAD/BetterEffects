# BCC+ Film Glow：由 BAE 自己的显卡算法绘制

2026-12-29，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BCC+ Film Glow（`BCC_FILMGLOW`）。

装了 BCC+ Film Glow 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待插件进程初始化与帧回读。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

在预乘 RGB 空间内按三段式管线计算：

1. 阈值、高光增强与去饱和提取（`Threshold w Boost + Desat`）：
   对输入预乘颜色 `c = max(rgb, 0)` 按阈值 `th = Threshold / 100` 计算超阈值分量 `t = max(c - th, 0)` 及通道对称的高光增强与跨通道溢色项（默认 `Desaturation = 100`），并处理低于阈值通道对亮部通道的抑制（`1 - clamp(c / th, 0, 1)^4`），最后线性乘以 `Color.rgb × (Intensity / 100)`。`View = Threshold` 与 `View = Threshold w Boost + Desat` 及 `Radius = 0` 直接在单遍着色器内输出。
2. 金字塔可分离双盒式（三角核）模糊：
   模糊核为两遍分数宽度盒式卷积（等效三角核），单盒半宽随图层高度与分辨率按 `r_box = 0.717 × Radius × (RadiusAxis / 100) × (layer_height / 512)` 缩放（自动响应半分辨率与四分之一分辨率渲染）。当 `2 × r_box <= 36` 像素时直接执行 1× 可分离水平/垂直共享内存卷积；更大半径时将首级 2× 降采样融合进提取着色器，在二次幂降采样金字塔上执行方差补偿后的三角核卷积（`conv_h`、`conv_v`），并将边缘模式（`Transparent`、`Repeat`、`Reflect`）锚定到图层边界，保证分块 ROI 渲染与整帧一致。
3. 合成（`compose`）：
   在全分辨率对模糊辉光做双线性采样，按 `glow_alpha = clamp(max(G.r, G.g, G.b), 0, 1)` 计算辉光不透明度。`View = Glow` 输出 `(G.rgb, glow_alpha)`；`View = Output` 支持 `Screen`（对大于 1 的 HDR 通道取 `max(I, G)`）、`Add` 与 `Normal` 三种混合模式，Alpha 采用 `in.a + glow_alpha × (1 - in.a)`，并在最终按色深量化裁切之前应用 `Mix with Original`。8 位与 16 位经 `fx_stored` 裁切，32 位浮点完整保留大于 1 的高亮值。

## 和原插件的差别

在 8 位和 32 位浮点下，使用 28 组合成测试图（512×512，涵盖 `spots` 多半径 `15 / 36 / 100` 与各向异性 `200% × 50%`、`Transparent / Repeat / Reflect` 边缘模式、`photo_like` 多阈值 `0 / 27 / 60`、`Screen / Add / Normal` 混合模式、`Mix with Original = 50`、`Output / Glow / Threshold / Threshold w Boost + Desat` 四种视图、半透明边缘、32 位浮点 HDR 1.8 以及典型暖橙辉光配置）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） | 最差 99% 像素差 | 最差最大像素差 |
|---|---:|---:|---:|---:|
| 8 位（19 组，`Rgba16Float`） | 0.442 | 1.325 | 8.53 | 68.98（阈值硬边界 1 级量化跳变） |
| 32 位浮点（9 组，`Rgba32Float`） | 1.234 | 2.163 | 12.52 | 35.61（HDR 1.8 点峰值处） |
| 典型暖橙配置（`I=15/5, R=36, Th=27, Screen, Reflect`，8 位） | 0.187–0.207 | 0.207 | 0.81 | 1.78 |
| 典型暖橙配置（`I=15/5, R=36, Th=27, Screen, Reflect`，32 位浮点） | 0.070–0.127 | 0.127 | 0.78 | 2.95 |

## 速度

4K（3840×2160）单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，不含原插件约 1.13 秒冷启动与 537 MiB 内存 / 100 MiB 显存常驻占用）：

| 配置 | 原插件（`.aex`） | BAE 显卡算法 |
|---|---:|---:|
| 典型配置（`R=36, I=15, Th=27`，8 位 / `Rgba16Float`） | 34.8 毫秒/帧 | 1.19 毫秒/帧（最低 1.16） |
| 典型配置（`R=36, I=15, Th=27`，32 位浮点 / `Rgba32Float`） | 86.0 毫秒/帧 | 1.78 毫秒/帧（最低 1.67） |
| 默认配置（`R=30, I=62, Th=37`，16f / 32f） | — | 1.23 / 1.69 毫秒/帧 |
| 大半径（`R=100, I=62, Th=27`，16f / 32f） | — | 1.24 / 1.70 毫秒/帧 |

## 参数与回退

按参数名和分组匹配，菜单按选项文字匹配，仅依据已安装插件声明的参数建立判定表，工程中残留的旧版无效参数 ID（如旧版 FX-Editor 序列化 ID）不会触发误回退。关闭状态的 `Pixel Chooser / Mocha`、`Compare Mode`、`Beat Reactor`、`RGB Independent`、`Secondary Glow` 子组参数，未指定图层时的 `Glow Matte Type`，以及 `GPU Rendering` 选项均被忽略。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `PixelChooser` 不为 `Off`，或 `View Mask / Matte` 打开
- `Mocha Project Data` 偏离默认值
- `Premultiplied` 取消勾选
- `Compare Mode` 不为 `Off`
- `Beat Reactor > Enable` 打开
- `Allow Resizing` 打开
- `RGB Independent Glows` 打开，或 `Enable Secondary Glow` 打开
- `Glow Matte Layer` 指定了图层
- `Extras > Threshold Color` 不为黑色
- `Glow from Alpha` 不为 0，或 `Glow Under Source` 不为 0
- `Desaturation` 不为默认值（100），或 `Boost Alpha` 不为默认值（100）
- `View` 处于已支持四种视图之外，`Edge Mode` 为 `Wrap` 或未知项，`Blend Mode` 不在 `Normal / Screen / Add` 之内
- 其余已安装插件声明但未识别的参数偏离初始值

代码在 `crates/bae-effects/src/effects/film_glow/`。
