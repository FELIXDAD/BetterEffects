# OpenFX 1.5.1 CPU 宿主

BetterEffects 启动后在后台发现系统插件。选择一个图层，在「效果」菜单末尾的 OpenFX 里选效果。没有可用插件时不显示这一项。扫描失败的文件和原因保存在插件启动记录里。插件更新或手动重扫时重新检查。宿主报告的名称是 `rimfx`，不会替用户处理授权窗口。

| 平台 | 默认扫描位置 | 示例插件在 `Gain.ofx.bundle/Contents/` 下的位置 |
| --- | --- | --- |
| Windows x64 | `C:\Program Files\Common Files\OFX\Plugins` | `Win64/Gain.ofx` |
| macOS | `/Library/OFX/Plugins` | `MacOS/Gain.ofx` |
| Linux x86-64 | `/usr/OFX/Plugins` | `Linux-x86-64/Gain.ofx` |

`OFX_PLUGIN_PATH` 中的目录先于默认位置。Windows 和 macOS 的列表用分号分隔，Linux 用冒号。以 `@` 开头的文件夹及包会被跳过。Windows、Linux 的 ARM64 目录分别是 `Win-arm64` 和 `Linux-aarch64`。

## 运行和存取

- Windows、macOS 用现有的 `bae-aex-runner --ofx`，Linux 发行包用 `bae-ofx-runner`。插件代码只在子进程中加载。扫描、编辑和渲染的实例彼此独立，画面由现有图像助手的共享内存传输。
- 优先选择 Filter，再依次尝试 General、Generator、Transition 中第一个插件声明支持的上下文。额外输入使用图层参数。CPU 图像支持 RGBA、RGB 和 Alpha，支持 Byte、Short、Half 和 Float。宿主对外声明每个助手一个 CPU 工作线程。
- 工程里的 `match_name` 包含转义后的插件标识、主版本和上下文，`plugin:id` 和 `plugin:version` 保存原标识和完整版本。参数名对应 `ofx:name:<id>`，值、关键帧和表达式沿用工程参数属性。缺装后仍可保存原工程。导出 .aep 前会提示先渲成影片，不替换原工程里的合成引用。
- 当前只处理逐行图像。GPU、Interact、DrawSuite、老式 OpenGL 手柄、Dialog、ParametricParameter 和 Retimer 尚未接入。仅支持通用显示 SDR 或场景线性空间的标记，不会自行应用 OCIO 变换。TimeLine 可读取，不能移动播放头。插件主动写入其他时刻的键、删除或复制键等请求返回缺少宿主能力。自定义字符串及 Bytes 可原样保存。

头文件取自 [ASWF OpenFX 1.5.1](https://github.com/AcademySoftwareFoundation/openfx/tree/OFX_Release_1.5.1/include)，版权见仓库根目录的 [THIRD-PARTY-NOTICES](../../THIRD-PARTY-NOTICES)。宿主在编译时定义 `BAE_OFX_HOST`，让 Windows 链接器跳过插件端导出声明。官方例子只作外部测试输入。

## 定向验证

下面的 Linux 命令在干净的测试账户运行。将 `OFX_SRC` 指向上述标签的源码，`OFX_PREVIOUS_EDITOR` 指向已解包的 0.2.18 正式版 `bae`。每次使用空的临时目录。图像对照用 ImageMagick，图形设备可用 Vulkan 软件适配器。

```sh
export OFX_EXAMPLES="$(mktemp -d)"
export BAE_HOME="$OFX_EXAMPLES/home"
export OFX_PROOFS="$OFX_EXAMPLES/proofs"
export OFX_PLUGIN_PATH="$OFX_EXAMPLES/plugins"
export BAE_OFX_RUNNER="$PWD/target/debug/bae-ofx-runner"
export OFX_RESAVE="$PWD/crates/bae-ofx-runner/tests/frames.py"
dir="$OFX_PLUGIN_PATH/Examples/Gain.ofx.bundle/Contents/Linux-x86-64"
mkdir -p "$dir" "$OFX_PROOFS"
c++ -std=c++17 -shared -fPIC -I"$OFX_SRC/include" "$OFX_SRC/Examples/Basic/basic.cpp" -o "$dir/Gain.ofx"
cp "$dir/Gain.ofx" "$OFX_EXAMPLES/Gain.ofx"
c++ -std=c++17 -shared -fPIC -I"$OFX_SRC/include" "$OFX_SRC/Examples/Invert/invert.cpp" -o "$OFX_EXAMPLES/Invert.ofx"
c++ -std=c++17 -shared -fPIC -pthread -Icrates/bae-ofx-runner/include crates/bae-ofx-runner/tests/probe.cpp -o "$OFX_EXAMPLES/Probe.ofx"
cargo build --locked -p bae -p bae-ofx-runner --bins
cargo test --locked -p bae-ofx-runner --test official -- --ignored official_effects instance_changes other_times
cargo test --locked -p bae-aex --lib installed_gain_survives -- --ignored
python3 "$OFX_RESAVE" target/debug/bae
```

最后两步用 0.2.18 的脚本接口新增合成、另存。新版读回参数原名、版本、未知二进制属性和两枚关键帧。脚本用帧服务取第 0、15、30 帧，再分别从磁盘工程导出 PNG。预览显示合成的黑底，比较时把 PNG 按其 Alpha 合成到同一黑底，逐像素检查 RGB，同时检查增益曲线数值。

单独检查失败缓存时，将 `OFX_PLUGIN_PATH` 改为仅含测试文件的新目录。

```sh
export OFX_PLUGIN_PATH="$OFX_EXAMPLES/refused"
export OFX_SCAN_MARKER="$OFX_EXAMPLES/enumerations"
dir="$OFX_PLUGIN_PATH/Declined.ofx.bundle/Contents/Linux-x86-64"
mkdir -p "$dir"
c++ -std=c++17 -shared -fPIC -Icrates/bae-ofx-runner/include crates/bae-ofx-runner/tests/declined.cpp -o "$dir/Declined.ofx"
cargo test --locked -p bae-aex --lib declined_modules_keep_real_diagnostics -- --ignored
```

`declined.cpp` 在一个文件里登记三个效果，分别拒绝当前宿主、要求独立授权和要求 GPU。两次扫描后枚举记录应恰有一个字节，三项原因都应保留。测试不需商业插件或授权。
