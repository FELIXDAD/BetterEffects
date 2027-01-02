# OpenFX 1.5.1 宿主

BetterEffects 启动后在后台发现系统插件。选择一个图层，在「效果」菜单末尾的 OpenFX 里选效果。没有可用插件时不显示这一项。扫描失败的文件和原因保存在插件启动记录里。插件更新或手动重扫时重新检查。宿主报告的名称是 `rimfx`，不会替用户处理授权窗口。

| 平台 | 默认扫描位置 | 示例插件在 `Gain.ofx.bundle/Contents/` 下的位置 |
| --- | --- | --- |
| Windows x64 | `C:\Program Files\Common Files\OFX\Plugins` | `Win64/Gain.ofx` |
| macOS | `/Library/OFX/Plugins` | `MacOS/Gain.ofx` |
| Linux x86-64 | `/usr/OFX/Plugins` | `Linux-x86-64/Gain.ofx` |

`OFX_PLUGIN_PATH` 中的目录先于默认位置。Windows 和 macOS 的列表用分号分隔，Linux 用冒号。以 `@` 开头的文件夹及包会被跳过。Windows、Linux 的 ARM64 目录分别是 `Win-arm64` 和 `Linux-aarch64`。

## 运行和存取

- Windows、macOS 用现有的 `bae-aex-runner --ofx`，Linux 发行包用 `bae-ofx-runner`。插件代码只在子进程中加载。扫描、编辑和渲染的实例彼此独立，画面由现有图像助手的共享内存传输。
- `--ofx-index` 只查找文件、核对修改时间和读取缓存。缓存失效时，主程序对每个文件分别启动受监视的助手，把描述回包交给索引助手检查。停用的文件不会启动。索引助手不加载插件，返回的效果定义沿用 AE 的注册入口。
- 优先选择 Filter，再依次尝试 General、Generator、Transition 中第一个插件声明支持的上下文。额外输入使用图层参数。CPU 图像支持 RGBA、RGB 和 Alpha，支持 Byte、Short、Half 和 Float。宿主对外声明每个助手一个 CPU 工作线程。
- 工程里的 `match_name` 包含转义后的插件标识、主版本和上下文，`plugin:id` 和 `plugin:version` 保存原标识和完整版本。参数名对应 `ofx:name:<id>`，值、关键帧和表达式沿用工程参数属性。缺装后仍可保存原工程。导出 .aep 前会提示先渲成影片，不替换原工程里的合成引用。
- 当前只处理逐行图像，尚未接入 Retimer。仅支持通用显示 SDR 或场景线性空间的标记，不会自行应用 OCIO 变换。TimeLine 可读取，不能移动播放头。插件主动写入其他时刻的键、删除或复制键等请求返回缺少宿主能力。自定义字符串及 Bytes 可原样保存。

## 设备渲染与画面手柄

- 使用支持 Float 和 RGBA 的设备插件时，编辑器在已有的 GPU 转换中准备从左下角起算的直通 RGBA32F。助手按实际可用设备协商 CUDA、Metal 或 OpenCL Buffer。助手与编辑器优先交接同一设备的缓冲区。队列结束后再交回输出，导入着色器按插件声明处理直通、预乘或不透明 Alpha。
- Metal 使用统一内存共享页。设备本地缓冲区的代码待实测，Windows 通过 D3D12 共享资源接 CUDA，Linux 通过 Vulkan 文件描述符接 CUDA 或支持外部内存的 OpenCL。显卡标识不同或导入失败时，CUDA 注册共享页，OpenCL 使用 `CL_MEM_USE_HOST_PTR`，编辑器无法直接映射时会回读和上传。未声明 OpenCL Image 支持。
- 插件允许 CPU 渲染，且设备初始化失败、平面格式不兼容或插件返回 `kOfxStatGPUOutOfMemory`、`kOfxStatGPURenderFailed` 时，助手可在本次调用中改走 CPU。取消、授权拒绝和一般插件错误不会触发重试。
- 支持 Interact V1、DrawSuite V1、ParametricParameter V1 和 Dialog V1。画面手柄沿用编辑器的投影，拖动坐标经过逆变换。键盘接口收到按键时补发对应的抬键事件。曲线可增删和移动控制点，用分段线性插值求值，各通道随效果参数存为二进制。曲线本身暂不支持按时间动画。
- 旧式手柄使用助手内的兼容 OpenGL 上下文和透明帧缓冲，回传裁去空白的图像。旧式纹理渲染用相同的离屏上下文，包含上传和读回。在扫描或渲染期间请求模态对话框会失败。参数编辑触发的请求在结束变更回调后交给助手主线程。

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

## 设备和交互验证

在单独的 Linux 测试目录里，先按上文设置 `OFX_SRC`、`OFX_EXAMPLES`、`BAE_OFX_RUNNER` 和 `OFX_PROOFS`。需要桌面 OpenGL 的开发包、EGL、OpenCL 的开发包和驱动。无硬件的 CI 可以使用 Mesa 和 PoCL。仅在软件设备测试时设置 `BAE_AEX_SOFTWARE_OPENCL=1`。

```sh
export OFX_PLUGIN_PATH="$OFX_EXAMPLES/devices"
inc=crates/bae-ofx-runner/include
tests=crates/bae-ofx-runner/tests
c++ -std=c++17 -shared -fPIC -I"$inc" "$tests/interact.cpp" -o "$OFX_EXAMPLES/Interact.ofx"
c++ -std=c++17 -shared -fPIC -I"$inc" "$tests/opencl.cpp" -lOpenCL -o "$OFX_EXAMPLES/OpenCL.ofx"
c++ -std=c++17 -shared -fPIC -I"$inc" -DTEST_CPU_FALLBACK "$tests/opencl.cpp" -lOpenCL -o "$OFX_EXAMPLES/Retry.ofx"
for name in DrawSuite Overlay; do
    c++ -std=c++17 -shared -fPIC -I"$OFX_SRC/include" "$OFX_SRC/Examples/$name/"*.cpp -lGL -o "$OFX_EXAMPLES/$name.ofx"
done
for name in OpenCL DrawSuite; do
    dir="$OFX_PLUGIN_PATH/$name.ofx.bundle/Contents/Linux-x86-64"
    mkdir -p "$dir"
    cp "$OFX_EXAMPLES/$name.ofx" "$dir/"
done
cargo build --locked -p bae-ofx-runner --bin bae-ofx-runner
cargo test --locked -p bae-ofx-runner --test official -- --ignored --test-threads=1 overlays:: gpu::
cargo test --locked -p bae-aex --lib -- --include-ignored --test-threads=1 opencl_external_frame frames_have_ae_s_rows
```

OpenCL 探针核对队列、上下文和内存对象，异步复制后单独改写一个像素。回退探针先提交相同工作，再报告 GPU 失败，要求 CPU 在另一角写入标记。画面手柄用官方 DrawSuite 和 Overlay，分别检查文本与线条、透明背景、拖动变更和释放。曲线探针在新进程中读回编辑后的曲线，同时核对对话框回调时序。
