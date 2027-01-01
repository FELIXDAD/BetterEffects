# BAE Roto · EfficientTAM Ti 512

本包使用 Yunyang Xiong 等作者发布的 [Efficient Track Anything](https://arxiv.org/abs/2411.18933) 模型，感谢所有作者和贡献者。[原仓库列出完整作者及致谢](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/README.md#acknowledgement)。

## 来源与许可

[发布方的许可声明](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/README.md#L98)明确将权重和代码列为 Apache License 2.0。完整条款见包内 [LICENSE](LICENSE)，与[该版上游许可](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/LICENSE)相同。

> Efficient track anything checkpoints and codebase are licensed under Apache 2.0.

上游[模型实现](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/efficient_track_anything/modeling/efficienttam_base.py)保留以下声明。

Copyright (c) Meta Platforms, Inc. and affiliates.

原始权重为 [efficienttam_ti_512x512.pt](https://huggingface.co/yunyangx/efficient-track-anything/blob/main/efficienttam_ti_512x512.pt)，共 71,620,052 字节，SHA-256 为 `7d4d652a465f0081391050932f45d8a66768ccc99c8ea393ce8a5927e83f3b9b`。

## BAE 所做的修改

BAE 将权重转换成半精度并重排，预计算位置表，编制适用于混合精度及 FP32 的 WGSL 着色器和调度表。没有重新训练模型。本包不包含上游 Python 运行环境。

据[论文第 4.1 节](https://arxiv.org/html/2411.18933v1#S4.SS1)，图像分割预训练使用 SA-1B，视频阶段使用 SA-V 和 10% 的 SA-1B。训练数据由各自的许可约束。本包不包含训练数据或评测素材。
- Source is [EfficientTAM Ti 512](https://huggingface.co/yunyangx/efficient-track-anything/blob/main/efficienttam_ti_512x512.pt) by Yunyang Xiong and colleagues.
- The [authors](https://github.com/yformer/EfficientTAM/blob/abcd061ebd3cc6e7527d152d75b890126aaa53f6/README.md#L98) license the checkpoints and code under [Apache 2.0](LICENSE).
- BAE converted and reordered the weights in half precision, precomputed position tables and added WGSL shaders and schedules. The model was not retrained.
