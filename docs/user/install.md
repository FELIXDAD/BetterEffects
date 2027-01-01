# 下载和第一次打开

到 [BAE 官网](https://rimlight.studio/docs/bae/#download) 或 [GitHub Releases](https://github.com/FELIXDAD/BetterEffects/releases/latest) 下载和你的系统对应的文件。请只从这两处下载。

| 系统 | 下载这个文件 | 要求 |
| --- | --- | --- |
| Mac（Apple 芯片） | `BAE-<版本>-aarch64-macos.dmg` | macOS 12 或更新版本 |
| Mac（Intel 处理器） | `BAE-<版本>-x86_64-macos.dmg` | macOS 12 或更新版本，从 BAE 0.2.18 起提供 |
| Windows | `BAE-<版本>-x86_64-windows.zip` | Windows 10 21H2 或更新版本、Windows 11，64 位（x64），支持 Direct3D 12 的显卡 |
| Mac | `BAE-0.2.17-aarch64-macos.dmg` | Apple 芯片（Apple Silicon），macOS 12 或更新版本 |
| Windows | `BAE-0.2.17-x86_64-windows.zip` | Windows 10 21H2 或更新版本、Windows 11，64 位（x64），支持 Direct3D 12 的显卡 |
| Linux（从 0.2.18 起） | `x86_64-linux.tar.gz` 或 `x86_64-linux.AppImage` | Ubuntu 22.04 及以上，x86_64，Vulkan |

## Mac

打开“苹果菜单 ▸ 关于本机”。“芯片”写着 Apple M 系列（如 M1、M2）的下 **aarch64**，“处理器”写着 Intel 的下 **x86_64**。

- Intel Mac 下成 Apple 芯片版时，可能会提示“无法打开应用程序‘BAE’，因为这台 Mac 不支持它”。请换下 `x86_64-macos.dmg`。
- Apple 芯片的 Mac 下成 Intel 版时，可能会提示安装 [Rosetta](https://support.apple.com/zh-cn/102527)，已装过的也可能直接打开。换成 `aarch64-macos.dmg` 跑得更快。自动更新只会更新已安装的那一版，换架构需要手动下载。

Intel 版用系统自带的解码。不要安装 arm64 的解码组件。AE 效果插件请选带 x86_64 代码的 Mac 版或通用版。Apple 芯片版会跳过只有 Intel 代码的 AE 效果插件。

### 安装和首次打开

1. 打开 DMG，把其中的 `BAE.app` 拖到旁边的“应用程序”（Applications）文件夹，推出磁盘映像。
2. 双击打开 BAE。BAE 用的是本地临时签名（ad hoc），没有 Developer ID 签名，也没有经过苹果公证，所以第一次打开时系统会说无法验证这个应用。先关掉这个提示。
3. 打开“系统设置 ▸ 隐私与安全性”（macOS 12 上是“系统偏好设置 ▸ 安全性与隐私 ▸ 通用”），找到关于 BAE 的提示，点“仍要打开”，再确认一次“打开”（可能要输入密码）。之后就能直接打开了。

0.0.1 的 Mac 版是 ZIP：解压后同样把 `BAE.app` 拖进“应用程序”。

## Windows

1. 把 ZIP 完整解压到一个文件夹（不要在压缩包里直接运行），双击 `bae.exe`。
2. 程序没有用发布者证书签名。如果出现“Windows 已保护你的电脑”（SmartScreen），点“更多信息”，再点“仍要运行”。

## Linux

从 0.2.18 起提供 x86_64 版。最低系统是 Ubuntu 22.04（glibc 2.35），也可用 Ubuntu 24.04。需要带 Vulkan 驱动的显卡，支持 X11 和 Wayland。其他发行版需满足相同的系统库条件。选文件时用桌面自带的 `xdg-desktop-portal`，精简桌面还要安装对应的后端。

### 安装到应用列表

在下载目录打开终端，按所下版本替换文件名中的版本号。

```sh
tar -xzf BAE-0.2.18-x86_64-linux.tar.gz
cd BAE-0.2.18-x86_64-linux
./install.sh
```

不用 sudo。应用保存在 `~/.local/lib/bae`，可从应用列表打开，也可运行 `~/.local/bin/bae`。安装脚本登记了 `.bae`、`.baez` 和 `.aep`。若双击仍打开原来的应用，在文件管理器里右键选择“打开方式”，选 BAE 并设为默认。卸载运行 `~/.local/lib/bae/install.sh --remove`，会保留个人插件、脚本和设置。

### 直接运行 AppImage

把文件放在自己有写权限的目录，运行以下两行。以后双击该文件即可，桌面文件关联由上面的安装脚本提供。

```sh
chmod +x BAE-0.2.18-x86_64-linux.AppImage
./BAE-0.2.18-x86_64-linux.AppImage
```

系统不允许挂载 FUSE 时，可以运行 `APPIMAGE_EXTRACT_AND_RUN=1 ./BAE-0.2.18-x86_64-linux.AppImage`。安装版和 AppImage 各自更新，自动更新会先验签，有对应差分包就先试差分包。要替换 AppImage 时请保留原文件和所在目录的写权限。

### 中文和输入法

BAE 用系统字体。缺中文字体时会用英文提示，Ubuntu 可运行 `sudo apt install fonts-noto-cjk` 后重启 BAE。先在系统里添加中文输入源，再用文字工具点进合成，输入拼音选字。

在 Ubuntu 22.04 和 24.04 上，以下四种组合均已用拼音输入“你好”并保存重开。Wayland 用 Sway 搭配 Fcitx 5、GNOME 搭配 IBus。其他桌面的输入法支持取决于桌面和输入法的配合。

| 桌面 | 输入法 | 设置与排查 |
| --- | --- | --- |
| X11 | Fcitx 5 | 启动 Fcitx 5 并启用中文输入法，确认 XIM 可用。可用 `XMODIFIERS=@im=fcitx ~/.local/bin/bae` 启动。 |
| X11 | IBus | 启用 IBus 的 XIM 支持并添加中文输入源。可用 `XMODIFIERS=@im=ibus ~/.local/bin/bae` 启动。 |
| Wayland | Fcitx 5 | 在桌面设置中启用 Fcitx 5 作为输入法，桌面须能把输入法接到 Wayland 的 text-input-v3。参见 [Fcitx 5 设置](https://fcitx-im.org/wiki/Using_Fcitx_5_on_Wayland)。 |
| Wayland | IBus | 在 GNOME 的键盘设置里添加中文输入源，切换到该输入源。需要桌面支持 text-input-v3。 |

Wayland 下没有候选框时，有 XWayland 的桌面可用 `env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET XMODIFIERS=@im=fcitx ~/.local/bin/bae` 走 X11。IBus 把 `@im=fcitx` 换成 `@im=ibus`。

### 视频、插件和扩展面板

- 安装包不带 FFmpeg。首次导入需要解码器的视频时，会提示下载约 49 MB 的组件，GitHub 和官网可以自动切换。请安装 `curl` 和 `xz-utils`。离线时可在另一台电脑下载提示中的 `.tar.xz`，点“选择下载好的文件…”，直接选原包，BAE 校验通过后才安装。
- 导出 H.264 或 HEVC 使用系统的 `ffmpeg`，Ubuntu 上运行 `sudo apt install ffmpeg`。HEVC 没有透明通道，带透明通道可选 ProRes 4444。BAE 内置 ProRes 读写。
- Windows 的 `.aex` 和 Mac 的 `.plugin` 不能在 Linux 上执行。缺失插件及其参数会随工程保留，预览和导出跳过缺少的效果。要交付相同画面，请在装有原插件的电脑上渲染或先把那部分预渲染成素材。
- AE 的 CEP 面板和 BAE 的网页扩展面板需要 WebView。Linux 版尚未接入 WebKitGTK，单独安装浏览器也无法启用这些面板。内置面板、脚本、协作、命令行和 MCP 不依赖 WebView。

## 更新

从 0.2.7 起，BAE 自己能更新。更早的版本要像上面那样手动装一次。Windows 上更新一直连不上、提示里有 0x80092012 的，也要手动装一次 0.2.14 或更新的，以后就能自动更新了。

打开一会儿以后，BAE 会先到 GitHub 看有没有新的正式版，开着时每六小时再看一次。有新版就在后台悄悄下好、检查好，这时你照常干活；播放、渲染和存盘的时候它会停下来让路。全部准备好了，主窗口右下角才出一个小框“BAE 某某版已经准备好”：

- **重启并更新**：没存的工程会先问你，重启后回到原来的工程。新版早就备好，几秒钟就能接着用。正在渲染、存盘或分析画面时不能重启，等它完成。
- **稍后**：接着干活，退出 BAE 时会自动换好。
- **⋯ → 跳过这一版**：不要这一版，出了更新的版本再告诉你。

想马上知道有没有新版，点“帮助 → 检查更新…”，或者“首选项 → 更新 → 立即检查”：有就下，没有会告诉你现在最新的是哪一版，连不上也会说。想自己下载，可以在“关于 BAE”、更新提示或“首选项 → 更新”里打开官网或 GitHub 下载页。

在“首选项 → 更新”里还可以：

- 关掉“在后台先下好，再问我要不要更新”：有新版先问你，点了“更新”才下载。
- 打开“不用问我，退出 BAE 时直接装好”：不出小框，下次打开就是新版。
- 关掉自动检查：除非你自己点检查，BAE 不为更新联网。

要知道的几件事：

- 从 0.2.17 起，GitHub 连不上或长时间没有响应时，BAE 会自动改从官网检查和下载更新。两处提供的是同一份签名安装包。检查更新时不会发送你的个人资料、电脑信息或工程内容。
- 平时只下载和你手上这一版不同的部分，大约是整个安装包的十分之一；版本隔得太远，或者 BAE 文件夹里少了文件，就下载整个安装包。
- 自己改过的 BAE 不会被盖掉：有新版先问你，换成官方版时原来的那份留着。见[让 AI 改 BAE](change-bae.md)。（从 0.2.12 起；更早的版本改过的，先关掉自动检查。）
- 安装包要有 BAE 的签名才会装。签名不对或下载坏了，会删掉并告诉你。
- 你放进 BAE 文件夹的插件和脚本不会动。
- 新版要是启动不了，会自动换回旧版并告诉你原因。
- Mac 上请先把 BAE 移到“应用程序”。从磁盘映像里直接打开的，或者 BAE 所在的文件夹你没有权限改的，不能自己更新，会给你下载页的链接。

命令行用 `bae update`；`bae update --check` 只看不装；改过的 BAE 要加 `--official` 才换。

## 各版本的说明

系统要求、首次打开的提示和已知问题见各版本的发布说明：[0.2.17](../releases/0.2.17.md) · [0.2.16](../releases/0.2.16.md) · [0.2.15](../releases/0.2.15.md) · [0.2.14](../releases/0.2.14.md) · [0.2.13](../releases/0.2.13.md) · [0.2.12](../releases/0.2.12.md) · [0.2.11](../releases/0.2.11.md) · [0.2.10](../releases/0.2.10.md) · [0.2.9](../releases/0.2.9.md) · [0.2.8](../releases/0.2.8.md) · [0.2.7](../releases/0.2.7.md) · [0.2.6](../releases/0.2.6.md) · [0.2.5](../releases/0.2.5.md) · [0.2.4](../releases/0.2.4.md) · [0.2.3](../releases/0.2.3.md) · [0.2.2](../releases/0.2.2.md) · [0.2.1](../releases/0.2.1.md) · [0.2.0](../releases/0.2.0.md) · [0.1.0](../releases/0.1.0.md) · [0.0.1](../releases/0.0.1.md)
