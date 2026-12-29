# BorisFX BCC Rays Textured：由 BAE 自己的显卡算法绘制

2026-12-29，Windows 11，NVIDIA GeForce RTX 5060（8 GB），BorisFX BCC Rays Textured OBSOLETE（`BCC3Rays Textured`）。

装了 BCC Rays Textured 时，常用参数组合由 BAE 的显卡算法直接绘制，不再等待插件的 CPU 进程。工程里保存的仍是原插件的名字、参数、表达式和关键帧，存回 `.aep` 在 AE 里照常打开、渲染。

算法是独立实现的，只对照插件对合成测试图与工程配置的输出结果校准；没有反编译，没有使用原插件的代码或着色器。

## 算法

从 `Light Source` 位置向四周按极坐标角度发射射线，分两遍计算着色器完成：

1. 第一遍计算着色器（`sweep_scalar` / `sweep_rgba`）：每个显卡线程负责一条射线角度，从输入范围最小半径扫到输出范围最大半径，按高斯距离衰减 `w_off(r) = w0 * exp(-c * max(0, r - r0)^2)` 做因果径向递推（上升沿叠加不对称二次累积项 `0.018 * (1 - w / w0) * max(0, s - acc)`）；当 `Texture Mode = On` 且半径处于 `Texture Radius + Texture Falloff` 内时，用 3D 脊状梯度噪声实时调制衰减权重 `w(r)`（随 `Texture Scale`、`Texture Flow Rate / Directon`、`Texture Morph Rate` 沿全分辨率图层坐标流动和形变）。结果按角度连续写入极坐标存储缓存。
2. 第二遍计算着色器（`compose`）：当 `Texture Mode = View` 时跳过射线扫描直接输出程序化噪声；否则双线性采样极坐标缓存，应用 `Intensity`、`Light Threshold`、`Color` 模式（`Colorize` 6 段色标含 `Color 2..5 On` 与 `Black/White Point`、`Squeeze`、`Gradient Offset`；`Image`；`Light Matte`）、`Source / Light Opacity`、直通空间 `Apply Mode` 合成及 `Mix w Original`。

当光源在画面外时，只扫描输出区域张开的角度扇区与有效半径区间，显存受设备 `max_storage_buffer_binding_size` 限制自动收敛。缩放分辨率（1/2、1/4）通过按全分辨率坐标计算半径、噪声和等效步进权重保持画面一致。当 `Texture Mode = Off`，或 `Texture Flow Rate` 与 `Texture Morph Rate` 同为 0 时，向渲染管线声明不随时间变化，便于帧缓存复用。

## 和原插件的差别

在 8 位（`Rgba16Float` / `Store::Whole8`）与 32 位浮点（`Rgba32Float` / `Store::All`，保留 HDR > 1.0）下，使用 71 组离线基准（48 组 `Texture Mode = Off`、17 组 `Texture Mode = View`、6 组 `Texture Mode = On` 工程配置）与原插件输出逐像素对比：

| 场景 | 深度 | 平均通道差（0–255） | 最差单组均值 | 99% 像素差（最差组） |
|---|---|---:|---:|---:|
| `Texture Mode = Off`（48 组全矩阵） | 8 位（28 组） | 0.535 | 1.038（`RL=80`） | 4.5 |
| `Texture Mode = Off`（48 组全矩阵） | 32 位浮点（20 组） | 0.403 | 0.789（`Color=Image`） | 14.0 |
| `Texture Mode = On`（工程配置，t=0/0.5/1.0 s） | 8 位（3 组） | 0.756–0.855 | 0.855 | 7.5–10.5（相关系数 0.9995–0.9997） |
| `Texture Mode = On`（工程配置，t=0/0.5/1.0 s） | 32 位浮点（3 组） | 0.627–0.746 | 0.746 | 7.0–10.5（相关系数 0.9995–0.9997） |

`Texture Mode = View` 的程序化噪声幅值分布（均值 0.224、标准差 0.161、中位数 0.197、90% 分位 0.458）与原插件（0.224 / 0.161 / 0.195 / 0.464）一致；纯流动位移相关性 `0.982–1.000`，纯形变相关衰减（0.05 s：0.903 对基准 0.895；0.25 s：0.073 对基准 ~0.00）对齐。

## 速度

4K（3840×2160）热态单帧显卡耗时（含提交同步，对比原插件 CPU 进程 8 位 66.4 ms / 32 位浮点 130.1 ms）：

| 场景 | 16 位浮点中位耗时 | 32 位浮点中位耗时 |
|---|---:|---:|
| `Texture Mode = On`（`RL=30`, `Colorize`） | 2.61 ms | 2.76 ms |
| `Texture Mode = Off`（`RL=30`, `Colorize`） | 2.19 ms | 3.74 ms |
| `Texture Mode = Off`（`RL=80`, `Colorize`） | 2.22 ms | 3.45 ms |
| `Texture Mode = Off`（`RL=30`, `Color=Image`） | 4.24 ms | 5.80 ms |

## 参数与回退

按参数名和分组路径匹配，菜单按选项文字匹配，忽略未在插件声明中的旧参数 ID 及已关闭功能组内的子参数。`Color 1..6` 由着色器直接读取，不进入回退判定列表，支持带颜色绑定表达式的工程图层在显卡上直接渲染。

以下情况从第一帧到最后一帧自动回退到原插件绘制（包括关键帧或表达式会触发这些项的情况）：

- `PixelChooser != Off`、`View Mask / Matte = true`、`Render Legacy PixelChooser = true` 或 `Legacy PixelChooser != Off`
- `Enable Beat Reactor = true`
- `Motion Tracker / Mocha` 启用（`Mocha Data0` 非默认、`Show Motion Path = true`、`Offset X/Y != 0`）或顶层 `Apply != None`
- 顶层 `Texture`（Strings / Shimmer）`!= Off`
- `Reduce Flicker != Off`
- `Color Source Layer` 指定了图层
- `Colorize` 下 `Color Space != RGB`、`Loop != Off`、`Hue != 0` 或 `Saturation != 0`
- `Look` 不是 `Default` 或 `Custom`（为 `Custom` 时若修改了 `Extend Rays / Contract Rays / Holdout Radius` 亦回退）
- `Ray Style != Detailed`、`Noise Map Texture > Downsample != Off` 或 `Texture Bias != 0`
- `Expand Source % > 0`
- `Light From` 选择边缘、卡通、反相、非预乘亮度或 PixelChooser 模式
- `Color` 选择 `Inverse Light Matte`、`Alpha` 或 `View Source`
- `Apply Mode` 选择非常规混合模式（如 `Difference`、`Scale Multiply/Screen`、`Boost *`、`Hue/Saturation/Color/Lightness`、`50 50 Mix` 等）
- 其余未识别参数不在默认值上

代码在 `crates/bae-effects/src/effects/bcc_rays/`。
