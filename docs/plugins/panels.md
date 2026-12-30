# 用网页写一个 BAE 扩展

## 先让面板显示选中的图层数

在空文件夹 `count` 里新建三个 UTF-8 文件。第一个叫 `bae-plugin.toml`，发布前把示例 ID 换成自己的。

```toml
schema_version = 1
[plugin]
id = "com.example.count"
name = "Count"
version = "1.0.0"
license = "Apache-2.0"
api = "1.1"
host = ">=0.2.14"
[[panel]]
id = "count"
name = "Count"
page = "index.html"
```

把 `<meta charset="utf-8"><button>数图层</button><output></output><script src="count.js"></script>` 写进 `index.html`。脚本单独写在包内的 `count.js`，不能用内联脚本或远程脚本。

```js
const out = document.querySelector("output");
document.querySelector("button").onclick = async () => {
    try { out.textContent = (await bae.query("selection.get")).layers.length; }
    catch (e) { out.textContent = e.message; }
};
bae.on("projectChanged", () => out.textContent = "工程已改，请重新数");
```

在上一级目录执行 `bae plugin check count`、`bae plugin pack count`。把生成的 `.baeplugin` 拖进 BAE 的插件市场，核对授权，打开“窗口 ▸ 扩展 ▸ Count”。选两层，点“数图层”，应该看到 2。调试时用 `out.textContent = JSON.stringify(result)` 显示返回值。普通浏览器里没有 `bae`。修改后提高版本号，重新打包安装，再打开面板。

## 申请权限、提交编辑和保存设置

在 `[[panel]]` **前**加 `[permissions]`，按需填写下面三项。权限属于整个扩展，BAE 会检查每次调用。

- `project = "read"` 是默认值。可查询 `selection.get`、`comp.list`、`comp.layers`（传 `{comp}`）、`prim.get`（传 `{path}`）。文件引用只给文件名。选 `"none"` 关闭工程访问，选 `"write"` 可运行[允许的命令](../../crates/bae-script/src/panel.rs)，不能执行任意脚本或读写文件。
- `network = ["https://api.example.org"]` 允许访问指定来源，默认不联网。写完整的 HTTPS 来源，不带路径或通配符。跨域请求仍需服务器同意。
- `render = true` 用于申请渲染权限，当前网页接口还不能取帧。

一次 `await bae.run([{id, params}, …])` 成功后一步撤销，失败整批回滚。见[图层错开](../../plugins/examples/stagger)和[缓动曲线](../../plugins/examples/ease-curve)。选中键的 `prim` 对应命令的 `path`，`time` 原样传递，每秒 705600000 单位。过冲可试缩放或分离维度的位置，空间路径共用一组速度。

`await bae.storage.set({amount: 2})` 整份替换设置，`await bae.storage.get()` 首次返回 `null`。每个扩展共用一份本机 JSON，最多 256 KiB，更新时保留，市场卸载时可选删除。不要放密码。

## 交到市场

将包和 `bae-plugin.json` 一起放到 GitHub Release。按[市场指南第 3 节](market.md#3-步骤)填写提交表，种类选 `panel`，缓动工具的分类选 `animation`。[种类表](market-kinds.md)标为仅登记时，先填表登记。
