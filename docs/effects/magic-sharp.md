# BCC+ Magic Sharp：由 BAE 自己的显卡算法绘制

2026-12-29，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BCC+ Magic Sharp（`BCC_MAGICSHARP`）。

装了 BCC+ Magic Sharp 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待插件进程初始化与帧回读。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

在预乘 RGB 空间内对每个启用的细节频段（Fine 1×、Small 2×、Medium 4×、Coarse 8×，有效半径按 `Sharpen Radius × 频段倍率 × 图层高度 / 1080` 随分辨率缩放）执行逐通道快速导向滤波（Fast Guided Filter）：

1. 降采样步长取 `stride = clamp(floor(r_px), 1, 4)`，子网格半径 `r_sub = r_px / stride`，使用可分离的分数宽度盒式核计算局部均值与方差，并按 `eps = 0.0001 + 0.001 × (100 - Edge Sensitivity)` 求解线性系数 `(a, b)` 及平滑后的 `(mean_a, mean_b)`（中间结果保持 32 位浮点，避免高 Edge Sensitivity 下半精度方差截断）。
   - `taps <= 3`（覆盖所有 `stride < 4` 及 `r_px < 12` 场景）走两遍工作组共享内存分块计算着色器（`guided_ab_tiled` + `guided_mean_ab_tiled`）。
   - 更大半径走四遍可分离盒式滤波（`box_h_moments`、`box_v_ab`、`box_h_ab`、`box_v_mean_ab`）。
   - 子网格坐标锚定到图层原点，确保分块 ROI 渲染与整帧输出一致。
2. 单遍全分辨率合成着色器（`compose`）对最多 4 个启用频段做双线性采样得到各频段基础层 `q_j = mean_a_j × I + mean_b_j`，按伸缩频段分解 `detail = Σ w_j × (prev_{j-1} - q_j)`（`prev_0 = I, prev_j = q_j`）累加细节，再依次应用软阈值（`Sharpen Threshold / 100`）、强度缩放（`2 × Sharpen Amount / 100`）、Rec.601 亮度/色度分离与 R/G/B 通道增益、可选的高光/中间调/阴影亮度区间权重（`Range Tuning`）以及 `Mix with Original`，保持 Alpha 不变。8 位与 16 位按标准量化裁切，32 位浮点完整保留大于 1 的高亮与边缘负向过冲。

## 和原插件的差别

在 8 位和 32 位浮点下，使用 77 组合成测试图（512×512，涵盖单频段 Fine/Small/Medium/Coarse 多半径与多强度、Sharpen Threshold、Edge Sensitivity 0–100、Luma/Chroma/R/G/B 通道调节、Highlight/Midtone/Shadow 区间调节、Mix with Original、半透明 Alpha 渐变、32 位浮点 HDR 1.6 以及真实工程常用多频段配置）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） | 最差 99% 像素差 | 最差最大像素差 |
|---|---:|---:|---:|---:|
| 8 位（42 组，`Rgba16Float`） | 0.068 | 0.260 | 1.10 | 2.84 |
| 32 位浮点（35 组，`Rgba32Float`） | 0.070 | 0.120 | 0.54 | 1.81 |
| 典型多频段配置（Fine 230/80 + Small 100，Th=2，R=1.5，ES=97.3，8 组） | 0.028–0.087 | 0.087 | 1.01 | 1.55 |

## 速度

4K（3840×2160）单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，不含原插件约 1.24 秒冷启动与 541 MiB 内存 / 102 MiB 显存常驻占用）：

| 配置 | 原插件（`.aex`） | BAE 显卡算法 |
|---|---:|---:|
| 典型多频段（Fine + Small，R=1.5，8 位） | 55.9 毫秒/帧 | 1.77 毫秒/帧（最低 1.41） |
| 典型多频段（Fine + Small，R=1.5，32 位浮点） | 113.6 毫秒/帧 | 1.78 毫秒/帧（最低 1.67） |
| 四频段全开（Fine + Small + Medium + Coarse，R=1.5，8 位 / 32 位） | — | 3.07 / 3.44 毫秒/帧 |
| 大半径可分离路径（Coarse，R=3.0，8 位 / 32 位） | — | 2.06 / 2.45 毫秒/帧 |

## 参数与回退

按参数名和分组匹配，菜单按选项文字匹配，仅依据已安装插件声明的参数建立判定表，工程中残留的旧版无效参数 ID 不会触发误回退。关闭的子组参数（如关闭 `Medium/Coarse Pass` 时的对应强度、关闭 `Compare Mode` 时的 Wipe/Right Offset、关闭 `PixelChooser` 时的 Mask/Gradient/Matte 子项）以及 `GPU Rendering` 选项均被忽略。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `PixelChooser` 不为 `Off`，或 `View Mask / Matte` 打开
- `Mocha Project Data` 偏离默认值
- `Premultiplied` 取消勾选
- `Compare Mode` 不为 `Off`
- `Range Preview` 不为 `Off`
- 其余已安装插件声明但未识别的参数偏离初始值

代码在 `crates/bae-effects/src/effects/magic_sharp/`。
