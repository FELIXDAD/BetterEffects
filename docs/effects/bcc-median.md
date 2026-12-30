# BCC Median：由 BAE 自己的显卡算法绘制

2026-12-29，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BorisFX BCC Median（`BCC3Median`）。

装了 BorisFX BCC Median 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待纯 CPU 插件进程初始化、帧回读与单帧约 80–91 毫秒的计算。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

在非预乘（Straight）RGBA 空间执行确定性二维百分位/中值滤波，核尺寸为 `wid_x × len_y`（`Median Width` 对应水平方向 X，`Median Length` 对应垂直方向 Y；勾选 `Lock Width to Length` 时两者同取 `Median Length`；按 `params.scale` 随预览分辨率缩放，核边界超出输入图像范围的采样直接裁剪并按有效像素数 `N_valid` 重算目标序号 `rank_goal = clamp(floor(N_valid × Median Level / 100), 1, N_valid)`）：

1. **共享内存分块预载**：每个 `[16, 8, 1]` 工作组协同将输出分块及核外扩区域（最大支持 `11 × 11` 核，单块最多 `26 × 18 = 468` 像素）一次性预载至工作组共享内存，消除内层循环的显存重复读取。
2. **`Mode = Pixel Selected by Channel`**：
   - 将窗口内像素按指定 `Channel` 量化至 `0..=255` 桶号（8 位使用整型亮度 `(77R + 150G + 29B) >> 8` 与 `Lightness = (max + min) >> 1`；32 位浮点使用 `floor((0.30R + 0.59G + 0.11B) × 255)`，同时在累加时完整保留超过 `1.0` 的 HDR 数值）。
   - 对 50% 分位的常用方形核（`2×2`、`3×3`、`5×5`），内部像素直接通过寄存器最小/最大选择网络求得精确的 `k_(1)`、`k_(3)`、`k_(11)` 桶号，随后单遍累加命中该桶的像素求均值；其余矩形核、任意 `Median Level` 及图像边界像素走零栈溢出的两阶段 16 桶（高 4 位 + 低 4 位）寄存器基数扫描。
   - `Preserve Alpha = true` 时保留中心像素原始 Alpha；`false` 时取命中桶的平均 Alpha。
3. **`Mode = A R G B Separately`**：将各像素四通道的 `0..=255` 桶号打包到单个 `u32` 中存入共享内存，对 R/G/B（及 `Preserve Alpha = false` 时的 A）分别独立求解第 `rank_goal` 桶并输出 `bin / 255.0`（`5×5` 50% 分位走同款 25 选 12 寄存器网络快速路径）。
4. **混合与存储**：按 `Mix with Original` 与原像素线性混合后重新预乘，经 `fx_stored` 执行对应位深的截断与量化（32 位浮点不做 `[0, 1]` 裁切）。

## 和原插件的差别

在 8 位（`Rgba16Float` / `Store::Whole8`）和 32 位浮点（`Rgba32Float` / `Store::All`）下，使用 43 组 512×512 合成测试图（覆盖锁定方形核 `1×1`、`2×2`、`3×3`、`5×5`、`8×8`，非对称矩形核 `5×1`、`1×5`、`5×2`、`2×5`，`Pixel Selected by Channel` 与 `A R G B Separately`，`Luminance / Lightness / Red / Green / Blue` 通道，`Median Level = 25 / 50 / 75`，`Preserve Alpha` 开/关，`Mix with Original = 0 / 50`，Alpha 渐变与透明镂空、HDR 1.6–1.8 高亮以及典型写实画面配置）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） | 最差 99% 像素差 | 最差最大像素差 |
|---|---:|---:|---:|---:|
| 8 位（25 组，`Rgba16Float`） | 0.0715 | 0.3105 | 1.970 | 4.077 |
| 32 位浮点（18 组，`Rgba32Float`） | 0.0004 | 0.0006 | 0.000 | 1.000 |
| 典型写实配置 `5×5`（8 位 / 32 位浮点） | 0.1253 / 0.0000 | 0.1253 / 0.0000 | 1.970 / 0.000 | 4.077 / 0.918 |
| 典型写实配置 `2×2`（8 位 / 32 位浮点） | 0.0856 / 0.0000 | 0.0856 / 0.0000 | 1.025 / 0.000 | 2.111 / 0.648 |

## 速度

4K（3840×2160）单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，不含原插件约 1.31 秒冷启动与 135 MiB 内存常驻占用）：

| 配置 | 原插件（`.aex`，纯 CPU） | BAE 显卡算法（8 位 / 32 位浮点） |
|---|---:|---:|
| `2×2`（`Pixel Selected by Channel`） | — | 1.06 / 1.22 毫秒/帧（最低 0.74 / 1.02） |
| `3×3`（`Pixel Selected by Channel`） | — | 1.02 / 1.02 毫秒/帧（最低 0.66 / 0.97） |
| `5×5`（`Pixel Selected by Channel`） | 91.2 / 81.4 毫秒/帧 | 1.52 / 1.50 毫秒/帧（最低 1.24 / 1.23） |
| `5×5`（`A R G B Separately`） | — | 1.82 / 1.85 毫秒/帧（最低 1.54 / 1.54） |
| `8×8`（`Pixel Selected by Channel`） | — | 6.76 / 6.75 毫秒/帧（最低 6.19 / 6.00） |
| `10×10`（`Pixel Selected by Channel`） | — | 9.56 / 9.32 毫秒/帧（最低 8.82 / 8.95） |
| `11×11`（`Pixel Selected by Channel`） | — | 10.67 / 10.59 毫秒/帧（最低 10.63 / 10.35） |

## 参数与回退

按参数名和分组匹配，菜单按选项文字匹配，仅依据已安装插件声明的参数建立判定表，工程中残留的无效参数 ID 不会触发误回退。关闭状态下的 `Compare` 子项、`PixelChooser / Mocha` 内部 Mask/Matte 子项以及 `Legacy PixelChooser` 后续非活动子项均被忽略；`Lock Width to Length` 恒为 `true` 时忽略 `Median Width`，`Mode` 恒为 `A R G B Separately` 时忽略 `Channel`。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `Compare Mode` 不为 `Off`
- `Apply` 不为 `None`，或 `PixelChooser` 不为 `Off`，或 `View Mask / Matte` / `Render Legacy PixelChooser` 打开
- `Legacy PixelChooser` 不为 `Off`
- `Mode` 为 `Selected Channel Only` 或 `Most Common Pixel`
- `Mode` 为 `Pixel Selected by Channel` 且 `Channel` 不在 `Luminance / Lightness / Red / Green / Blue` 内
- `Median Angle != 0`、`Enable Fractional Radius = true` 或 `Softness > 0`
- `Compositing` 不为 `None`
- 有效核宽或核长大于 `11`（超出显卡快速路径上限，大半径由原插件滑动直方图处理）
- 其余已安装插件声明但未识别的参数偏离初始值

代码在 `crates/bae-effects/src/effects/bcc_median/`。
