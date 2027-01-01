# 用扩展提供素材和练习工程

[English](market-footage.en.md) · BAE 0.2.18 · API 1.2

从 BAE 0.2.18 开始，扩展可以只放素材和清单。安装后，在“效果和预设”里展开“素材”，按名称查找，拖到项目面板就能导入。拖到合成或时间轴会同时创建图层，撤销一次就能撤回这次导入。教程也可以从“文件 › 新建 › 从模板”打开。

## 写清单

每件素材在 `bae-plugin.toml` 中占一条 `[[data]]`。下面这个扩展把同目录下的 `grid.png` 放进素材列表。

```toml
schema_version = 1

[plugin]
id = "org.example.footage-picture"
version = "1.0.0"
name = "Two-tone grid"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"

[[data]]
id = "sample"
kind = "picture"
name = "Two-tone grid"
file = "grid.png"
```

`id` 在包内唯一，`name` 为 1 到 128 个可打印字符。可以加 `description` 和[分类编号](market-kinds.md) `category`。中文名写在 `locales/zh-CN.toml`。

```toml
[data.sample]
name = "双色网格"
```

每包最多 256 条，素材包压缩前后都不能超过 30,000,000 字节。文件路径从扩展目录开始，不能指向包外。只提供数据的扩展无需申请脚本权限。

| kind | file 示例 | 内容和检查 |
|---|---|---|
| `picture` | `grid.png` | PNG、JPG 或 JPEG 单张图片，最多 6400 万像素。检查文件头并解码图片。 |
| `video` | `stripe.mp4` | 自包含 MP4 或 MOV。检查视频轨、尺寸、媒体数据和外部引用。建议用 H.264，并在使用端检查解码和播放。 |
| `sound-effect` | `click.wav` | WAV 或 MP3，检查文件头并试读开头的声音。 |
| `music` | `cue.wav` | WAV 或 MP3，沿用音效检查。 |
| `model` | `triangle.glb` | GLB 2.0。模型和贴图放在同一文件里，不能另外引用磁盘文件。 |
| `graphic` | `dot.svg` | 最多 2 MiB 的 SVG，转成可编辑的形状合成。不要使用导入器会跳过的元素或属性。 |
| `tutorial` | `move.baez` | 练习工程，使用“打包项目”收齐素材，不能依赖其他工程。包内最多 4096 项，解压后不超过 30,000,000 字节。打开时创建未命名工程。 |

## 试用和交接

[七个样例的生成脚本](../../plugins/examples/footage/make.py)需要 Python 3、可执行的 BAE 和支持 libx264 的 ffmpeg。以下命令在仓库根目录运行，输出目录要用一个新目录。脚本在 `samples/<kind>/` 下为上表每种素材各写一份清单、中文名称和示例文件。最后两条只检查和打包图片样例，其他六种换成对应的种类编号即可。

```sh
python3 plugins/examples/footage/make.py samples bae
bae plugin check samples/picture
bae plugin pack samples/picture
```

上架检查和安装都使用同一份检查逻辑。报错时按文件名和原因修改，再按[上架步骤](market.md#3-步骤)试装。可以试着把双色网格拖到同一合成两次，保存成 `.bae` 后卸载扩展，再打开工程。两个图层都应能显示，工程旁的 `BAE Footage` 中只有一份网格。

尚未保存的工程先在 BAE 数据目录保留副本。首次保存为 `.bae`、导出为 `.aep` 或另存到其他文件夹时，BAE 把引用的素材收进新工程旁的 `BAE Footage`，同一内容和格式只存一份。写入失败时保留原引用。卸载扩展会撤下入口，已经用到的素材和形状仍然可用。

共享 `.bae` 时，团队成员也要能访问旁边的 `BAE Footage`。发送给共享盘以外的人时，使用“收集文件”或打包成带素材的 `.baez`。协作方式见[协作说明](../user/collab.md)。
