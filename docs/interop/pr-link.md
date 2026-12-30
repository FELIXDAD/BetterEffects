# BAE 和 Premiere 直接连着用

Premiere 里一个小面板，和开着的 BAE 走本机连接。BAE 的合成放在 Premiere 的时间轴上，在 BAE 里一改，那边自动换上；Premiere 里选中几个片段，一点就进 BAE 做动效。

用法：文件 > 导出 > 把面板装进 Premiere Pro，重开 Premiere，窗口 > 扩展 > BAE。面板上两个按钮：“用 BAE 编辑”“放到时间轴”。

## 代码在哪

| 部分 | 在哪 |
| --- | --- |
| 渲合成、只重渲变了的帧、记住渲过什么 | `crates/bae-ui-motion/src/live.rs`、`layer_render.rs`，拼视频在 `crates/bae-media/src/splice.rs` |
| 选中的片段变成一个合成 | 命令 `timeline.import` 的 `clips` 参数，`crates/bae-interop-edit` |
| Premiere 里的面板 | `bridges/pr/panel/`。改了它要重新签名：`python3 bridges/pr/sign.py` |
| 把面板装进 Premiere | `crates/bae-interop-edit/src/panel.rs` |
| BAE 和面板之间的本机连接 | `apps/bae/src/premiere_link.rs`、`local_link.rs` |
| 不用 Premiere 的测试 | `bridges/pr/tests/harness.js`，用一个假的 Premiere |

## 怎么做

1. **放到时间轴**：BAE 把合成渲到工程旁边的“工程名 素材/Premiere”文件夹。有透明的用 ProRes 4444，画面盖满的用 ProRes 422。合成有声音就带上。面板导入，放到播放头的位置，在那一段所有片段的上面；声音放在那一段空着的音频轨上，没有空的就加一条。
2. **改了就更新**：停手半秒后，只重渲改动碰到的那几帧，没变的帧原样抄过去，写成新文件，再让面板换上。片段在 Premiere 里做的裁剪、效果、关键帧都不动。旧文件等 Premiere 不再用了才删，每个合成只留最新一份；用过的文件名都记着，关着的 Premiere 工程以后再打开，也能换到最新的。一次改动超过四分之三的帧、尺寸或长度变了、声音变了，就整段重渲。正在播放或导出时不渲，等空下来再说。
3. **用 BAE 编辑**：面板让 Premiere 把这条序列单独存成一个 `.prproj`（比 XML 带的多），连同选中的是哪几个一起交给 BAE，变成一个合成并打开；再按第 1 条放回去，盖住原来的片段。原片段留在下面，关掉，不删。
4. **断了怎么办**：BAE 没开时 Premiere 照常播现有文件；重新打开后面板比一下，旧的就更新。

渲之前看磁盘够不够，不够先提示。正在写的文件用临时名，写完再换名。

面板用 CEP，Premiere 2022 到 26 都能用。Adobe 说 2028 年 12 月起默认关掉 CEP；新的 UXP 面板不许连不加密的本机地址，要多做一层证书，以后再换。

不做成 Premiere 的导入器插件：插件的数据结构只写在 Adobe 的 SDK 头文件里，规矩是不许用；出错会带着 Premiere 一起崩；交给别人时对方也要装 BAE。

资料：[Premiere 脚本手册](https://ppro-scripting.docsforadobe.dev/)、[UXP 联网限制](https://developer.adobe.com/premiere-pro/uxp/resources/recipes/network)、[CEP 停用时间](https://developer.adobe.com/uxp/migration-center/)。

## 面板和 BAE 说什么

面板读状态文件夹里的 `premiere-link.json`（端口和这次启动的口令），往 `http://127.0.0.1:端口/link` 发一个 JSON，`do` 是：

| `do` | 带什么 | 回什么 |
| --- | --- | --- |
| `hello` | — | `app`、`project`、`folder`（面板可以往里写文件的文件夹，`take` 只读这里面的） |
| `comps` | — | `comps`：在 Premiere 里的每个合成，见 `live.rs` 的 `LiveComp`。面板每 0.7 秒问一次；没人问的时候 BAE 不渲 |
| `send` | `id`，不写就是打开着的合成 | `id` |
| `take` | `file`、`sequence`、`clips` | `id`：新合成 |
| `shown` | `files`：旧文件里 Premiere 还在用的 | — |

出错时回 `error`，是给用户看的话。
