# Mac 可选解码组件的发布清单

这是 Apple Silicon 版的构建产物。工作流只上传到 Actions。发布前由发布负责人复核编解码器名单、分发许可和第三方专利授权。允许替换动态库，不在用户协议中限制为调试所作修改而进行的逆向工程。

- 在同一发布页提供 `BAE-FFmpeg-arm64.zip`、`BAE-FFmpeg-arm64-sources.tar.gz`、`build-ffmpeg-macos.sh`、本文、组件清单和 SHA-256。对应源码保留与该二进制相同的下载渠道和访问条件。
- 组件含 [FFmpeg 8.1.3](https://ffmpeg.org/releases/ffmpeg-8.1.3.tar.xz) 的四个共享库，遵循 LGPL 2.1 或更新版本。许可证随附在 `ffmpeg/LICENSE.txt`。BAE 在运行时动态加载这些库，用户可以用兼容 ABI 的构建替换。详见 [FFmpeg 许可说明](https://ffmpeg.org/legal.html)。
- libavcodec 内含静态链接的 [dav1d 1.5.5](https://download.videolan.org/pub/videolan/dav1d/1.5.5/)，版权与 BSD 许可条款见 `ffmpeg/LICENSE.dav1d.txt`。两份上游源码没有修改。源包还附 FFmpeg 签名、发布密钥、构建脚本、许可证和配置。
- 在安装 Xcode 命令行工具、GnuPG、Meson、Ninja 和 pkg-config 的 Apple Silicon Mac 上，用 Bash 运行构建脚本。脚本与本说明放在同一目录。核对脚本固定的发布密钥指纹及 dav1d 摘要。检查产物列表、解包大小与下载字节数，核验四个动态库的架构、临时签名、最低系统与依赖。使用正式应用的离线目录验证后再填下载地址、长度和摘要。
- 将组件压缩包中的 `ffmpeg` 目录放进应用提示的 `Decoders` 目录。不要将源包里的文件复制进应用。组件清单仅记录构建开关，不能据此推断每种素材均已验证。
