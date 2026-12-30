# Sapphire S_Sharpen：由 BAE 自己的显卡算法绘制

2026-12-30，Windows 11，NVIDIA GeForce RTX 5060（8 GB），Sapphire S_Sharpen（`S_Sharpen`）。

装了 Sapphire S_Sharpen 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待插件进程初始化与帧回读。没装插件时和别的缺插件一样。首选项里可切换是否由 BAE 绘制，关闭后由原插件绘制。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图输出的结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

进入滤波前按 `Opacity` 选项处理 Alpha 与预乘状态：`All Opaque` 先解预乘并在输出时将 Alpha 设为 `1.0`；`Normal` 直接在预乘 RGB 上滤波并在输出时将 `a <= 1e-6` 的像素 RGB 置零；`As Premult` 先解预乘、滤波后再重新乘回原 Alpha。8 位与 16 位按标准范围裁切，32 位浮点完整保留大于 `1.0` 的高亮与锐化过冲。

- **`Quality = Best`**：四尺度保边域变换归一化卷积（Domain Transform Normalized Convolution，DT-NC），各尺度空间标准差为 `sigma_k = [0.5, 1.0, 2.0, 4.0] × Small Detail Size × scale`，梯度权重比为 `ratio_k = sigma_k / Edge Threshold`，随后按以下公式重建细节：
  - `B_4 + Σ tanh(17/16 × g_k × (B_k - B_{k+1}))`，其中 `g_k = 1 + Sharpen Amp × chan_gain × (Scale_k - 1)`。
  - 当 `Sharpen Luma == 1` 且 `Sharpen Chroma == 1` 时，RGB 三通道共用 L1 均值梯度度量并乘以 `(Red, Green, Blue)` 通道增益；否则拆分为亮度 `Y = 5/16 R + 8/16 G + 3/16 B` 与色度 `C = RGB - Y` 打包进单个 `vec4(C.rgb, Y)` 并行滤波，分别乘以 `Sharpen Chroma` 与 `Sharpen Luma`（与原插件一致，拆离亮色模式下 `Sharpen Red/Green/Blue` 不参与 Best 模式计算）。
  - 执行路径按半径自动选择，并在图层坐标网格上锚定，确保分块 ROI 与整帧渲染一致：
    1. 小半径（`halo_3 <= 18`，对应 1× 缩放下 `Small Detail Size <= 1.85`）：全部 4 个尺度在全分辨率下执行 `N = 2` 分块共享内存滤波（`64×4` 水平 / `4×64` 垂直，中间纹理使用 `Rgba16Float`）。
    2. 中等半径（`halo_1 <= 29` 且半分辨率 `halo_3_half <= 29`，覆盖 1× 下 `1.85 < Small Detail Size <= 6.0`）：`B_1` 与 `B_2` 在全分辨率下执行，`B_3` 与 `B_4` 在图层原点对齐的 2×2 降采样网格上执行，并在垂直合成阶段通过 4 采样联合双边上采样（Joint Bilateral Upsampling）与全分辨率 `B_0` 融合。
    3. 更大半径（1× 下 `Small Detail Size > 6.0`）：执行完整的 `N = 3` 可分离 HV-HV-HV 通道滤波。
    4. 当 `Edge Threshold <= 0` 或 `Small Detail Size <= 0` 时，RGB 保持恒等，仅执行 `Opacity` 与输出位深规范化。
- **`Quality = Fast`**：三遍可分离 1D 盒式模糊（在图层边界内做半像素反射边界扩展），总半半径 `R = round(Sharpen Width × scale)` 均分至三遍，再按 `orig + Amp × detail` 做反锐化掩模并应用 `Sharpen Luma`、`Sharpen Chroma` 与 `Sharpen Red/Green/Blue`。当 `R <= 66` 且图层宽高足够时走两遍 256 像素条带滑动窗口着色器（`32×1` 水平 / `1×32` 垂直，`O(1)` 每像素），否则回退到通用可分离盒式滤波。

## 和原插件的差别

在 8 位与 32 位浮点下，使用 95 组 512×512 合成测试图（68 组主测试集 + 27 组补充测试集，覆盖阶跃边缘、多频纹理、单像素脉冲 PSF、4 个细节频段独立调节、多组 `Small Detail Size` / `Sharpen Width` / `Edge Threshold` / `Sharpen Amp`、亮色分离与 RGB 增益、`Fast` 模式、三种 `Opacity` 模式、半透明 Alpha 渐变以及 32 位浮点 HDR 1.6 高光）与原插件输出逐像素对比：

| 测试集合 | 平均通道差均值（0–255） | 最差单用例均值（0–255） |
|---|---:|---:|
| 8 位全集（34 组，`Rgba16Float`） | 0.109 | 0.906（`thresh_050_step_8u`） |
| 32 位浮点全集（61 组，`Rgba32Float`） | 0.210 | 2.465（`luma_only_step_32f`） |
| 典型多频段配置（Best，Amp=0.25，SDS=6.0，ET=0.14，Luma=1.19，Chroma=1.24；纹理图 8 位 / 32 位） | 0.212 / 0.178 | 0.739 / 0.710（阶跃图） |
| 默认参数（Best，Amp=1.0，SDS=2.4，ET=0.15；纹理图 8 位 / 32 位） | 0.375 / 0.373 | 0.225 / 0.213（阶跃图） |
| `Quality = Fast`（Width=26.88，Luma=1.19，Chroma=1.24；纹理图 8 位 / 32 位） | 0.122 / 0.057 | 0.278（`fast_w60_imp_32f`） |

## 速度

单帧稳态耗时对比（NVIDIA GeForce RTX 5060 8 GB，BAE 显卡算法列为 20 帧流水线均值 / 单帧同步中位数）：

| 分辨率与配置 | 原插件（`.aex`，8 位 / 32 位） | BAE 显卡算法（16 位浮点） | BAE 显卡算法（32 位浮点） |
|---|---:|---:|---:|
| 4K 默认参数（Best，SDS=2.4） | 163.3 / 196.1 毫秒/帧 | 3.41 / 4.18 毫秒/帧 | 3.74 / 4.85 毫秒/帧 |
| 4K 多频段亮色分离（Best，SDS=6.0，Y+C） | 163.3 / 196.1 毫秒/帧 | 9.70 / 10.33 毫秒/帧 | 9.72 / 10.83 毫秒/帧 |
| 4K Fast 模式（Width=26.88，Y+C） | — | 1.76 / 2.32 毫秒/帧 | 2.07 / 2.46 毫秒/帧 |
| 1080p 默认参数（Best，SDS=2.4） | 28.4 / 31.5 毫秒/帧 | 0.90 / 1.27 毫秒/帧 | 0.99 / 1.25 毫秒/帧 |
| 1080p 多频段亮色分离（Best，SDS=6.0，Y+C） | 28.4 / 31.5 毫秒/帧 | 2.39 / 2.82 毫秒/帧 | 2.46 / 2.98 毫秒/帧 |
| 1080p Fast 模式（Width=26.88，Y+C） | — | 0.51 / 0.72 毫秒/帧 | 0.59 / 1.18 毫秒/帧 |

## 参数与回退

按参数名和选项文字匹配，仅依据已安装插件声明的参数建立判定表。仅影响宿主界面叠加预览的 `Show Small Detail Size`、非激活模式下的子参数（如 `Best` 模式下的 `Sharpen Width`、`Fast` 模式下的 `Edge Threshold` / `Small Detail Size` / 四档 `Scale * Details`）以及未启用遮罩时的 Mask/Matte 子参数均被安全忽略。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式可能触发这些项的情况）：

- `Mask from Layer` / `Matte from Layer` 已连接图层
- `Mask from Path` / `Matte from Path` 非关闭状态（不为 `None` / `Off`）
- `Mocha` 工程数据（`mocha` 字节块）非空
- `Show Mocha Only` 打开
- `Quality` 或 `Opacity` 为未识别选项
- 其余已安装插件声明但未识别的参数偏离默认值

代码在 `crates/bae-effects/src/effects/s_sharpen/`。
