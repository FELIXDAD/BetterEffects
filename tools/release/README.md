# 本机制作候选包

在本机用同一次提交、同一版 Rust 制作五个文件。GitHub 只负责传递草稿与运行验收。签名密钥只交给负责签名的人。这里的脚本不会登录、上传、正式签名或发布。

## Mac 上的四个包

准备一个独立、干净、分离 HEAD 的工作树，路径固定，保留其专用 `target`。指定完整的提交号和一个新的私有候选目录，目录按 `<版本>-<候选号>` 命名。先查看计划。需要 Python 3.9 以上版本、与工作树匹配的 Rust 1.100.1 和带 macOS 26.5 SDK 的 Apple 开发工具。

```bash
pack=(python3 -B tools/release/local_pack.py)
args=(--tree "$TREE" --sha "$COMMIT" --out "$OUT")
"${pack[@]}" plan "${args[@]}"
```

先确认没有 AE、渲染或其他编译占用机器。通过本机的独占锁运行，追加 `--stop-file 路径` 可传入外部停机标记，能重复指定。下面以安装了 aectl 的机器为例。冷编一次开始前留 16 GiB，热编留 12 GiB。内存压力警告记入日志。系统压力严重、停机标记出现或可用空间低于 9 GiB 时，脚本只结束自己启动的命令组。日志记录各步秒数、按秒采样的进程组常驻内存峰值和可用空间低点。

```bash
aectl lock --lock-timeout 60 -- "${pack[@]}" all "${args[@]}" --sysroot "$JAMMY" --stop-file "$MEMGUARD_STOP"
```

也可以按授权范围将 `all` 换为 `arm`、`intel`、`mac`（两种架构）或 `linux`。分批时共用同一个候选目录、工作树和工具链，最后运行 `"${pack[@]}" manifest "${args[@]}"`。中途失败先核对日志，已交付的文件与符号不会被覆盖。不要混用不同提交或手改包名。

- Apple 与 Intel 的目标目录分开。依赖并行两路，链接一路。两包分别用 `--official`，核对清单、macOS 12.0、两个程序的架构、签名页、动态依赖和 dSYM UUID。正式发布前另做窗口、兼容性及升级验收。
- 链接用的 macOS SDK 固定为 26.5，与 0.2.17 正式版一致。脚本只在打包进程里选用该 SDK，并在打包前和从 DMG 解出后核对两个程序的 `LC_BUILD_VERSION`。SDK 缺失、版本错误或清单记录不符都停。
- 应用最低系统始终是 macOS 12.0。Apple 芯片按 12.0 链接并弱引用 CoreAudio。Intel 按 11.0 链接以保留延迟绑定，只有未用到的回环音频清理函数 `AudioHardwareDestroyProcessTap` 可以晚于 12.0 且延迟解析。两种方式都必须通过 `oldest_macos.py`。分别指定 `--mac-link weak` 和 `--mac-link lazy` 可做对比，使用不同的候选目录记录结果。
- Linux 需要已支持 Linux 打包的源码，Rust 的 x86_64 GNU 目标和宿主 llvm-tools。PATH 中需要 Zig、cargo-zigbuild、pkg-config、gtar、mksquashfs、unsquashfs 及 curl。`JAMMY` 指向从 Ubuntu 22.04 amd64 解出的开发库及其运行库，含 ALSA、udev、Wayland、xkbcommon 和 Fontconfig。跨编译只给目标设置 pkg-config，使用 `x86_64-unknown-linux-gnu.2.35`，打包时用不带版本的三元组。两包共用主程序，检查 GLIBC、链接依赖和包内程序摘要。
- 如果 Linux 的 Rust 标准库放在私有目录，可传 `--rust-sysroot` 指向含有 `lib/rustlib/x86_64-unknown-linux-gnu` 的组件根目录。无需改宿主机的 Rust。
- Zig 0.17 不接受主程序要求的 `--icf=all`。依赖由 Zig 构建，最终 ELF 由系统 Clang 和 Rust 自带的 LLD 链接。Jammy 目录还须包含 libc6-dev、libgcc-11-dev 及对应运行库，保留 lib64 加载器链接并把指向根目录的软链接改为目录内的相对路径。Linux 符号保存在 `symbols/x86_64-unknown-linux-gnu/bae.dwp`。
- 输出目录根下放四个包和 `packages-mac-m6.json`。分目标的核验记录包含实际字节数、SHA-256 和用时，生成清单后移到同级 `.receipts/<版本>-<候选号>/`。符号在 `symbols/<目标>/`，同提交的工具和提交号在 `tool/xtask` 和 `tool/commit`。

仅 0.2.18 和 0.2.19 适用的主程序上限为 Apple 芯片 44 MiB、Intel 和 Windows 各 53 MiB。Linux 仍为 60 MiB。打包及生成清单时均核对主程序字节数。

## Windows 上的一包

由获准的看守启动构建。把同提交程序在看守下预编译出的着色器目录交给 `xtask dist`，目录内应有 `v1/*.dxbc`。传入此参数时 xtask 不会再次启动程序。构建脚本须另行核对着色器数量、内容和两份 PDB。以下命令使用本次构建的 xtask，最后一步在 Windows 本机写清单。

```powershell
& $Xtask dist --no-build --official --baked-fxc $Baked
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& $Xtask list --check $Zip
if ($LASTEXITCODE) { exit $LASTEXITCODE }
python -B tools/release/local_pack.py windows-manifest --tree $Tree --sha $Commit --out $Out
if ($LASTEXITCODE) { exit $LASTEXITCODE }
```

`$Zip` 是放在 `$Out` 内的本次 Windows ZIP。将两份 PDB 归档到 `symbols/x86_64-pc-windows-msvc/`。清单 `packages-win-5090.json` 使用 ZIP 中主程序的字节数和 SHA-256。交接时由指定人员将各机的包和对应清单上传到同一份未发布的预发行草稿 `cand-<版本>-<候选号>`。接收方核对两份清单的提交号、Rust 版本、五个包的文件名与字节数、SHA-256。任何一项不符都停止交接。
