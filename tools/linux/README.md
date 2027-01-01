# Linux 出包验收

## 本机打包

正式包和候选包在本机制作。目标为 `x86_64-unknown-linux-gnu`，使用 Ubuntu 22.04 对应的系统库（glibc 2.35）。macOS 上先安装 `brew install gnu-tar squashfs`，Linux 上需要 GNU tar 和 `squashfs-tools`。还要有 Python 3 和 curl。以下命令使用本机已经编好的 Linux 程序。构建时显式传 `--target x86_64-unknown-linux-gnu`，主程序位于 Cargo 构建目录的 `x86_64-unknown-linux-gnu/release/bae`。

```sh
version="${version:?set the release version without the v prefix}"
dist="${CARGO_TARGET_DIR:-target}/dist"
name="BAE-$version-x86_64-linux"
cargo xtask dist --no-build --official --target x86_64-unknown-linux-gnu
python3 tools/linux/check_payload.py "$dist/$name"
tools/linux/appimage.sh "$dist/$name"
(cd "$dist" && shasum -a 256 "$name.tar.gz" "$name.AppImage")
```

两种包使用同一份主程序。脚本校验 [AppImage 运行时及许可证](https://github.com/AppImage/type2-runtime/tree/20251108)，用 `mksquashfs` 制作文件系统，报告两个文件的字节数、差值和额外时间。签名前用 `cargo xtask list --check` 复查两个包。把两份文件都列入发布的 SHA256SUMS 和 `cargo xtask sign` 参数。不要把本机的字体或 FFmpeg 放进目录。

## 验收草稿发布

本机上传两个文件到同一份草稿发布后，手动运行 [Linux desktop check](../../.github/workflows/linux.yml)，填草稿的完整标签，如 `v0.2.18`。GitHub [只向有推送权限的调用者列出草稿](https://docs.github.com/en/rest/releases/releases#list-releases)，因此验收任务需要读取草稿所需的 `contents: write` 权限。令牌只显式传给下载步骤。工作流只发 GET 请求，按原名取两份文件，核对 GitHub 记录的 SHA-256，依次在 Ubuntu 22.04 和 24.04 检查。不编译、不打包、不改草稿。只上传验收记录和截图。

## 从用户下载的包开始

Ubuntu 22.04 和 24.04 各用一个干净的桌面，按 `linux.yml` 安装运行依赖，使用 `tools/linux/start_check.sh <tar.gz> <空的结果目录>`。同目录有 AppImage 时也检查它的启动。测试使用临时 HOME、BAE_HOME 和安装目录，Xvfb 及软件 Vulkan 只验证功能。

脚本检查安装、菜单、退出、新建合成与形状、中文文字、MP4 导出和导入、播放、桌面文件关联、保存和回读 .aep。用 MCP 写入中文只能检查字形和工程读写。按[输入法配置表](../../docs/user/install.md#中文和输入法)在四种组合中分别用文字工具输入“你好”，检查预编辑、候选框、选字不重复、撤销、保存重开。无中文字体时检查英文提示。用带真实 Vulkan 显卡的电脑检查首选项里的显卡、自动档和手动档，重启后再次核对。

解码器另测一次干净安装。在未装 FFmpeg 8 共享库、未放解码器的桌面导入 H.264 视频，确认 BAE 先询问下载。断开其中一个来源，确认续传、切换、校验、完成后继续导入。离线选择损坏的包应拒绝安装。打开带缺失插件的工程要看到提示，存回 .aep 并在原系统核对插件名、参数、关键帧。

## 同一个工程的三帧

取 Ubuntu 22.04 验收产物的 `Shapes.bae` 和 `frames/`。该合成只有背景和运动的形状，避免把系统字体差别算进渲染误差。另两台电脑用同次发布的安装包，各自设置临时 `BAE_HOME`，传入同一个 `Shapes.bae`。

```sh
python3 tools/linux/roundtrip.py <bae程序> Shapes.bae <该系统的输出目录>
python3 tools/linux/compare_frames.py <Linux帧目录> <Windows帧目录> <Mac帧目录>
```

比较脚本需要 Pillow。它逐对报告 0、12、24 帧的 RGBA 变化像素数、最大通道差和平均通道差。记录图片和差值，有差别时查原因。Windows、Mac 的发布字节数和速度用同一配置、同一场景、同一机器在接入前后各量一次。

## 测试升级

只用隔离的测试构建。两个相邻版本必须共用一把新建的测试密钥和本机的模拟发布页，测试包不得用于发布。把密钥放在工作树外，以下变量只在测试构建的进程里设置。

```sh
test_key="${test_key:?set the path of a disposable test key outside the repository}"
export BAE_UPDATE_RELEASES=http://127.0.0.1:8123/releases
export BAE_UPDATE_KEY="$(cargo xtask update-key --key "$test_key")"
cargo xtask dist --official --for-trying-updates
tools/linux/appimage.sh target/dist/BAE-<版本>-x86_64-linux
```

旧版、新版各生成一份，两种包分别放进旧版目录和新版目录。用同一临时密钥为新版整包和差分包签名。

```sh
cargo xtask sign "$new"/*.tar.gz "$new"/*.AppImage --from "$old" --key "$test_key"
python3 -B tools/linux/update_itself.py "$old" "$new"
```

脚本使用回环地址的发布页，分别检查 tar.gz 和已改名的 AppImage 通过整包与差分升级、换新后能启动、版本号和文件字节一致、相邻用户文件保留。需要一并验收窗口时，用下面的命令替换上面的最后一行。必须用隔离的虚拟桌面，脚本会点“重启并更新”，检查两种包从后台下载到用新版重新打开原工程，并保留窗口截图。另用未保存的工程确认保存提示。

```sh
xvfb-run -a -s '-screen 0 1600x1000x24' python3 -B tools/linux/update_itself.py \
  "$old" "$new" out/Shapes.bae out/updates
```
