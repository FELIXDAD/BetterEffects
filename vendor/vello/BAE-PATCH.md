# vendor/vello：为什么有这份拷贝

这里是 crates.io 上的 vello 0.12.0，通过根 `Cargo.toml` 的 `[patch.crates-io]` 替换掉注册表里的 vello。许可证（MIT 或 Apache-2.0）见同目录的 `LICENSE-MIT` 和 `LICENSE-APACHE`。拷了 `src/`、`Cargo.toml`、`Cargo.toml.orig`、`README.md` 和两份许可证，都是原样。

## 改了什么

- `src/shaders.rs` 用 `vello_shaders::shaders()` 取代 `vello_shaders::SHADERS`。
- Mac 创建计算管线时，`src/wgpu_engine.rs` 在实际编译线程调用 `src/util.rs` 的 `compile_metal_pipeline`。失败的管线只重试一次。串行和并行初始化都把第二次失败经 `src/shaders.rs` 或 `src/lib.rs` 交回调用者。并行初始化提前结束时，其他线程发送结果发现接收端关闭就停止。

## 为什么

`vendor/vello_shaders` 把着色器文本压缩后放进可执行文件，第一次用时解开，所以不能再是常量（见那边 `BAE-PATCH.md` 的第 6 处）。vello 按值取常量里的文本，不改它就只能把 155 KB 文本原样放进程序。

Metal 偶尔无法编译同一份计算着色器。wgpu 30 会把这类错误报成 Validation 或 Internal。错误作用域只对当前线程有效，调用 `Renderer::new` 的线程无法接住其他编译线程的报错。

## 以后升级 Vello 怎么办

把新版本从 `~/.cargo/registry/src/*/vello-<版本>` 拷过来替换本目录（同样的文件），保留这两处改动和本文件。`vendor/vello_shaders` 要一起换到对应的版本。在 Mac 跑 `cargo test -p bae-vector --test gpu metal_retries_a_failed_pipeline` 核对编译次数及错误返回，再核对一次正常渲染。
