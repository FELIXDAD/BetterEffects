# BCC Unsharp Mask：由 BAE 自己的显卡算法绘制

2026-12-30，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BorisFX BCC Unsharp Mask（`BCC3Unsharp Mask`）。

装了 BorisFX BCC Unsharp Mask 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待纯 CPU 插件进程初始化、帧回读与单帧约 21–55 毫秒的计算，也避免了每个插件进程约 135 MiB 内存与上百个工作线程的常驻开销。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

在预乘（Premultiplied）与非预乘（Straight）RGBA 空间之间执行确定性可分离二维框形反锐化掩模，有效盒半径按 `r_box = floor(Radius * params.scale * 7 / 6)` 随预览分辨率缩放（覆盖范围 `[-r_box, +r_box]`，边界仅对落在输入矩形内的像素求平均）：

1. **水平盒形模糊（Pass 1）**：
   - 半径 `r_box <= 64` 时使用 `[128, 1, 1]` 共享内存分块滑动求和（每组处理 `512` 像素宽度），超出后切换至 `[64, 1, 1]` 分段滑动窗口，均保持 `O(1)` 每像素复杂度。
   - 8 位模式（`Store::Cut` / `Store::Whole8`）下将直通颜色量化至 `0..=255` 整数并按 `floor(R * A / 255)` 预乘，水平平均做整除截断；32 位浮点与 16 位模式保持连续浮点预乘平均。
2. **垂直盒形模糊与反锐化合成（Pass 2）**：
   - 将垂直滑动窗口求和与反锐化、通道选择、阈值裁切及原图混合合并在同一计算着色器中完成（32 位浮点且 `r_box <= 15` 时使用 32 行工作组环形缓存避免二次显存读取）。
   - 对模糊后的预乘颜色按模糊 Alpha 反解为 Alpha 加权直通均值 `b_st = blur_pm.rgb / blur_pm.a`，增益按 `amt_q = round(Amount * 256 / 100)` 计算 `gain = amt_q * 3 / 256`。
   - 对 `Output Channels` 选中的通道（支持全部 9 项：`RGBA`、`RGB`、`Alpha`、`Red`、`Green`、`Blue`、`Red and Green`、`Red and Blue`、`Green and Blue`）计算锐化值，在 8 位（及 32 位浮点的 Alpha 通道）先裁切到有效范围再施加软阈值收缩（8 位阈值 `round(Threshold) / 255`，32 位浮点阈值 `(Threshold + 1) / 256`）。
   - 按 `Mix with Original` 与原图混合（`Mix = 100` 时在未启用 `Reduce Flicker` 时直接输出原图），重新预乘后经 `fx_stored` 写出。
3. **可选垂直抗闪烁滤波（Pass 3）**：
   - 启用 `Reduce Flicker` 时追加一遍 3 抽头垂直加权滤波（上下边界钳位）：`1-2-1` 使用 `(16, 32, 16) / 64`，`2-3-2` 使用 `(18, 28, 18) / 64`，`1-1-1` 使用 `(21, 22, 21) / 64`。

## 和原插件的差别

在 8 位（`Rgba16Float` / `Store::Whole8`）和 32 位浮点（`Rgba32Float` / `Store::All`）下，使用 66 组 512×512 合成测试图（覆盖写实图、阶跃/条纹边图与中心脉冲图，包含 `Radius = 1..30`、`Amount = 0..200`、`Threshold = 0..50`、全部 9 种 `Output Channels`、`Mix with Original = -50 / 50 / 100` 以及全部 4 种 `Reduce Flicker` 模式，含 HDR 高亮与半透明边缘）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） | 最差最大像素差 | 最差 Alpha 均值差 |
|---|---:|---:|---:|---:|
| 8 位（33 组，`Rgba16Float`） | 0.09389 | 0.47241 | 15.0369 | 0.00931 |
| 32 位浮点（33 组，`Rgba32Float`） | 0.00004 | 0.00018 | 0.0034 | 0.00000 |
| 典型参数 `R=12, Amt=12, Thresh=0`（写实图，8 位 / 32 位浮点） | 0.08825 / 0.00001 | 0.08825 / 0.00001 | 3.0059 / 0.0002 | 0.00437 / 0.00000 |
| 默认参数 `R=1, Amt=50, Thresh=0`（写实图，8 位 / 32 位浮点） | 0.15820 / 0.00007 | 0.15820 / 0.00007 | 5.4089 / 0.0014 | 0.00416 / 0.00000 |

## 速度

4K（3840×2160）单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，不含原插件约 182 毫秒冷启动与 136 MiB 内存常驻占用）：

| 配置 | 原插件（`.aex`，纯 CPU） | BAE 显卡算法（8 位 `16f` / 32 位浮点，流水线稳态） | BAE 单帧同步中位 |
|---|---:|---:|---:|
| `Radius=12, Amount=12, Off` | 20.99 / 55.00 毫秒/帧 | 1.563 / 1.854 毫秒/帧 | 1.761 / 2.309 毫秒/帧 |
| `Radius=1, Amount=50, Off`（默认） | — | 1.251 / 1.636 毫秒/帧 | 1.711 / 2.032 毫秒/帧 |
| `Radius=30, Amount=100, Off` | — | 2.087 / 4.579 毫秒/帧 | 2.306 / 4.802 毫秒/帧 |
| `Radius=12, Amount=12, 1-2-1` | — | 1.781 / 2.916 毫秒/帧 | 2.224 / 3.277 毫秒/帧 |

## 参数与回退

按参数名和分组匹配，菜单按选项文字匹配，仅依据已安装插件声明的参数建立判定表，工程中残留的无效参数 ID 不会触发误回退。关闭状态下的 `Compare` 子项、`PixelChooser / Mocha` 内部 Mask/Matte/Mocha 子项以及 `Legacy PixelChooser` 后续非活动子项均被忽略；`Radius`、`Amount`、`Threshold` 与 `Mix with Original` 的关键帧与表达式直接在显卡上运行。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `Compare Mode` 不为 `Off`
- `PixelChooser` 不为 `Off`，或 `View Mask / Matte`、`Render Legacy PixelChooser` 打开
- `Legacy PixelChooser` 不为 `Off`
- `Apply Mode` / `Apply`（若版本声明）不为 `Normal` / `None`
- `Output Channels` 或 `Reduce Flicker` 处于未识别的选项值
- 其余已安装插件声明但未识别的参数偏离初始值

代码在 `crates/bae-effects/src/effects/bcc_unsharp/`。
