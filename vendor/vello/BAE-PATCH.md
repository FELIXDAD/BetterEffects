# vendor/vello：为什么有这份拷贝

这里是 crates.io 上的 vello 0.12.0，通过根 `Cargo.toml` 的 `[patch.crates-io]` 替换掉注册表里的 vello。vello_encoding 仍然从 crates.io 来，vello_shaders 见 `vendor/vello_shaders`。许可证（MIT 或 Apache-2.0）见同目录的 `LICENSE-MIT` 和 `LICENSE-APACHE`。拷了 `src/`、`Cargo.toml`（原样）、`Cargo.toml.orig`、`README.md`。

## 改了什么

加了一个函数，两处都有 `BAE patch` 注释，别的一字不差：

- `src/lib.rs` 的 `Renderer::free_buffers`：把 Vello 留着下次用的缓冲全放掉，返回放掉了多少字节。
- `src/wgpu_engine.rs` 的 `WgpuEngine::free_pool`：清空缓冲池，上面那个函数调它。

## 为什么

Vello 画一次要七块固定大小的缓冲，合计 165 MB，和画什么、画多大没有关系。画完它们回到 Vello 自己的缓冲池，再也不还。BAE 画过一次文字就一直占着这些显存，哪怕后来只是开着，或者只放视频。

上游没有还的办法：缓冲池是私有的，只有把整个 `Renderer` 扔掉，而重建要把着色器全编一遍。

什么时候还，在 `crates/bae-vector/src/render.rs` 的 `BUFFERS_STAY`。

## 以后升级怎么办

1. 先看上游有没有还缓冲的办法；有就删掉这份拷贝和根 `Cargo.toml` 里的 `vello` 补丁行。
2. 否则把新版本从 `~/.cargo/registry/src/*/vello-<版本>` 拷过来替换本目录（同样的文件），把那两个函数加回去，保留本文件，跑 `cargo test -p bae-vector --lib --features render -- the_buffers_go`。
