# 把插件放进插件市场

照着做，十分钟能发出第一个。要有：一个写好的插件（没有就先看[快速开始](quickstart.md)）、一个 GitHub 账号、BAE 0.2.7 或更新的版本。

## 1. 补上市场要的东西

在 `bae-plugin.toml` 里加一段，再放一张图和一份许可证：

```toml
[plugin]
id = "com.example.halftone"        # 发出去以后不能改
version = "1.0.0"
api = "1.0"
name = "Halftone"
description = "Prints the picture as dots."   # 列表里的一句话
authors = ["Example Studio"]
license = "MIT"

[market]
category = "stylize"
tags = ["print", "dots"]
cover = "images/cover.jpg"
about = "几句话说清楚它做什么、怎么用。"
changes = "First version."
repository = "https://github.com/example/halftone"
```

```text
com.example.halftone/
  bae-plugin.toml
  LICENSE
  images/cover.jpg         640 × 360，不超过 400 KB，最好就是用它做出来的画面
  locales/zh-CN.toml       中文名字和说明，没有也能发，但大多数用户看中文
  shaders/…
```

`category` 有哪些、`[market]` 还能写什么，见[清单参考](manifest.md#market)。

```toml
# locales/zh-CN.toml
[plugin]
name = "半调网点"
description = "把画面印成网点。"

[market]
about = "……"
changes = "第一版。"
tags = ["印刷", "网点"]
```

## 2. 检查，打包

```sh
bae plugin check com.example.halftone
bae plugin pack com.example.halftone      # 得到 com.example.halftone-1.0.0.baeplugin
bae plugin install com.example.halftone-1.0.0.baeplugin   # 自己先装上试试
```

`bae` 就是 BAE 本身：macOS 是 `/Applications/BAE.app/Contents/MacOS/bae`，Windows 是安装文件夹里的 `bae.exe`。

## 3. 放到你自己的 Release

在你的仓库新建一个 Release（比如 `v1.0.0`），把 `.baeplugin` 传上去，复制它的下载地址。放上去以后不要再换这个文件：市场按文件的指纹认它，换了就装不上。改了东西就发一个新版本。

## 4. 登记

把 BAE 的仓库 fork 一份，在里面运行：

```sh
bae plugin release-entry com.example.halftone-1.0.0.baeplugin \
  --url https://github.com/example/halftone/releases/download/v1.0.0/com.example.halftone-1.0.0.baeplugin
```

它写好 `market/entries/com.example.halftone.json`，图放进 `market/pictures/`。提交这两处，开一个 PR 到 `dev`。别的文件都不用动，`market/catalog.signed` 也不要动，那是我们签名用的。

## 5. 等检查

机器会查：格式、大小、指纹、名字撞没撞、许可证、源代码在不在，然后在真的 BAE 里装上、画一帧、再卸掉。查出问题会写在 PR 的检查结果里，改完重新推就行。

过了以后我们看一眼再合：

| 你的插件 | 我们看什么 |
|---|---|
| 只有效果、预设、模板 | 说明和图对不对得上 |
| 带脚本 | 源代码从头到尾看一遍，写明看的是哪一版 |

合进去以后，我们签名发布，用户的 BAE 半小时内就能看到。

## 更新和撤下

- **新版本**：改 `version`，写 `changes`，从第 2 步再走一遍。同一个登记文件会多出一个版本，旧的留着。
- **撤下**：开一个 PR 删掉登记文件，写一句原因。已经装了的不受影响。
- **有害的**我们会直接撤下，并在用户的 BAE 里停用，告诉他们原因。

## 什么不收

- 原生代码（`.dll`、`.dylib`、`.aex`、`.plugin`）。以后会开放，由我们从源代码编译。
- 看不懂的脚本（`.jsxbin`、压缩混淆过的）。
- 收费的、只能试用的、要注册的。
- 不是你的东西：破解的插件，Adobe 或别人的素材、图标、预设。
- 名字像别人产品的。
- 偷偷收集信息的。要上网必须写在 `[permissions]` 里，用户装之前会看到。

## 出错对照

| 说什么 | 怎么办 |
|---|---|
| 里面的“……”不是插件可以带的文件 | 删掉它，或者它本来就不该在文件夹里（编译产物、压缩包） |
| 要放进插件市场，这个包还缺：…… | 照第 1 步补上 |
| 这个版本已经发布，不能换成别的文件 | 改 `version`，发新版本 |
| 用默认参数看不出变化 | 把默认值调到一放上去就看得见 |
