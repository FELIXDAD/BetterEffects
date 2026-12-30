# vendor/vello_encoding：为什么有这份拷贝

这里是 crates.io 上的 vello_encoding 0.12.0（vello 0.12.0 用的那个版本），通过根 `Cargo.toml` 的 `[patch.crates-io]` 替换。许可证（MIT 或 Apache-2.0）见同目录的 `LICENSE-MIT` 和 `LICENSE-APACHE`。

## 改了什么

都有 `BAE patch` 注释：

1. `src/math.rs`：加了 `Transform::placed` 和两个常量 `SHEET`（16，Vello 瓦片的边长）、`GRID`（1024，每像素分几格）。
2. `src/resolve.rs`：写出每个字的变换时，两处 `*transform * …` 换成 `transform.placed(…)`。

其余文件和 crates.io 上的一字不差（没有拷 `Cargo.lock`）。

## 为什么

BAE 把一帧里的文字和形状拼进一张大图一起画（`crates/bae-vector/src/batch.rs`）。同一层拼在哪个位置，看这一帧还有谁；显存不够丢掉、后来再画的，位置就变了。原来每个字的位置是“字在行里的位置 + 这一行在大图里的位置”，用 `f32` 直接加，结果的末几位随大图里的位置变，画出来个别像素差 1 级，同一份工程导两遍就可能不一样。

现在先把大图里的位置拿掉（整数个瓦片，没有误差），在自己的坐标里算完，对齐到 1/1024 像素，再把位置加回去。16384 以内，`f32` 能准确表示每个 1/1024，所以最后这一步没有误差。线段的端点由 `vendor/vello_shaders` 的 `flatten.wgsl` 用同样的办法处理，两边的 16 和 1024 要一致；每层自己的变换由 `bae_vector::render::on_grid` 先对齐。

## 以后升级 Vello 怎么办

从 `~/.cargo/registry/src/*/vello_encoding-<版本>` 重新拷，照上面两处改，保留本文件。验证：`crates/bae-vector` 的 `a_raster_is_the_same_wherever_it_is_in_its_atlas`、`crates/bae-text` 的 `a_text_is_the_same_among_others`（没打补丁都不过）。
