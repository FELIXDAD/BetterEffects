# Roto 模型包

`pack.py` 仅用于本地制作模型包，使用 Python 3 标准库。需要已经过核对的离线导出文件。脚本不联网，不执行模型代码，不读取签名密钥，不接收素材。仓库只保留工具、格式说明和致谢。

## 制作测试包

在仓库外新建输出目录，传入下列路径。输入摘要固定在脚本中。换权重、重排、着色器或调度时应复核并更换包版本。

```sh
python3 tools/roto/pack.py --weights "$weights" --license "$license" \
  --mixed "$mixed" --fp32 "$fp32" --out "$output"
python3 -B -m unittest discover -s tools/roto -p test_pack.py
```

- `weights` 是半精度和预计算表合成的 `ready.f16`，`license` 是原仓库 [LICENSE](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/LICENSE)。
- `mixed` 下有 `mixed/whole/bundled` 和其中引用的 WGSL。`fp32` 下有 `graph`、`dims`、`k/` 和 `shared/`。
- 输出文件名为 `BAE-ROTO-1.0.0-etam-ti512.zip`，文件已存在会停止。包内的 `files.json` 与 `bae_delta::Packed` 对齐，默认 `official=false`。压缩包回读通过后才输出总长度和 SHA-256。
- 发布负责人核对[致谢](CREDITS.md)、许可全文和两条推理路径后，才可在空目录用 `--official` 生成待签名文件。该选项只设置清单字段。正式签名由发布负责人通过现有 `cargo xtask sign` 完成。下载端须先校验签名、产品、版本、文件名、总长度及完整摘要，再读包。包内短摘要只用于识别构建内容。

## 二进制格式 1

包内七项为 `weights.f16`、`dims.bin`、`mixed.bin`、`fp32.bin`、`LICENSE`、`CREDITS.md`、`files.json`。两个程序文件各自独立，整数均为小端，索引从 0 开始。

| 顺序 | 内容 |
|---|---|
| 头 | 8 字节 `BAEROT01`，四个 u32 依次为路径编号、缓冲区数、着色器数、调度数。混合精度为 0、461、172、1179，FP32 为 1、546、93、1179。 |
| 阶段 | 17 个 u32，依次为 `SECTIONS` 的 16 个起点和调度总数。相邻两个数表示左闭右开区间。 |
| 缓冲区 | 每项三个 u32，依次为类型、目标字节数、源字节偏移。类型 0 为 `SCRATCH` 顺序的工作区，1 为复制权重，2 为半精度转 FP32，3 为复制尺寸表。类型 2 读取目标长度的一半。 |
| 调度 | 每项 12 个 u16，依次为着色器索引、三维工作组数、绑定数、最多六个按绑定顺序排列的缓冲区索引，余位填零。 |
| 着色器 | 每项为一个 u32 字节数、对应长度的 UTF-8 WGSL 源码、补齐到四字节边界的零。 |

调度只保留 GPU 操作及其参数。原型的输入序列和检查路径均已剔除。最后两个固定分辨率输出阶段供对照验证使用，实际接入须在低分辨率遮罩处交还 BAE 定边。
