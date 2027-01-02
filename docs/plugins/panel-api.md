# 写一个扩展面板

[English](panel-api.en.md) · BAE 0.2.19 · API 1.3

面板在「窗口 ▸ 扩展」里打开，可以停靠或浮动。Windows 用 WebView2，macOS 用 WKWebView。网页入口是扩展包内的 HTML，脚本用 `<script src="panel.js"></script>` 引入。宿主提供 `window.bae`。没有 Node.js、CEP 对象或宿主原生代码入口。

按[本地打包与安装说明](market.md)装好示例后，在「窗口 ▸ 扩展」里按下表的标题打开。示例把英文名称和说明写在 `bae-plugin.toml`，把中文翻译放在 `locales/zh-CN.toml` 的 `[plugin]` 和 `[panel.<id>]` 中。宿主只加载已安装的网页面板，工程目录和 `BAE_PLUGIN_PATH` 中的网页不会执行。

| 菜单标题 | 最低版本 | 试一试 |
|---|---|---|
| [Align positions · 位置对齐](../../plugins/examples/panel-align/) | BAE 0.2.19，API 1.3 | 选两层以上，点「对齐 X」或「对齐 Y」，以首个选中图层为准。一次撤销整批改动。 |
| [Node graph · 小节点图](../../plugins/examples/node-graph/) | BAE 0.2.18，API 1.2 | 选一层，点「应用节点图」，拖动增益，点「反相」切换旁路。点输入或输出查看画面，用「取中心色」读取像素。连线随图层保存。 |
| [Stagger · 错开图层](../../plugins/examples/stagger/) | BAE 0.2.14，API 1.1 | 选两层以上，点「依次错开 0.1 秒」。这个样例特意保留 API 1.1，演示旧面板在新版宿主中继续使用。 |

## 在插件市场提供设置

在 `[plugin]` 中写明 `api = "1.3"` 和 `host = ">=0.2.19"`。旧版无法读取 `[[setting]]`。安装后，用户在「插件市场 ▸ 已安装」点齿轮就能调整。以「位置对齐」为例，试试调整偏移、打开「取整到像素」，再点「对齐 X」。

```toml
[[setting]]
key = "strength"
type = "slider"
name = { zh = "强度", en = "Strength" }
help = { zh = "调整效果强度。", en = "Adjust the effect strength." }
default = 50
min = 0
max = 100
step = 1
unit = "%"
```

最多 40 项，按清单顺序显示。每个 `key` 在包内唯一，只用小写英文字母、数字和连字符。名称和可选的单句说明至少包含 `zh`、`en`，也可加其他语言标签。每项必须有合法的 `default`。

| 类型 | 值和限制 |
|---|---|
| `toggle` | `true` 或 `false` |
| `slider` | 有限数值，位于 `min` 到 `max` 之间，从下限起按正数 `step` 递增。可加显示单位 `unit`。 |
| `choice` | 字符串，取自该项的 `options`，例如 `options = [{value="a", name={zh="甲", en="A"}}]`。各选项值唯一。 |
| `text` | 最多 256 个 Unicode 字符 |
| `color` | RGB 十六进制字符串，如 `"#58A3FF"` |

```js
const settings = await bae.settings.get()
const stop = bae.settings.on(values => render(values.strength))
```

网页面板用 `await` 读取。订阅时先收到当前值，用户改动后收到全部新值，隐藏的面板再次显示时补发。调用 `stop()` 取消订阅。脚本插件每次执行时同步调用 `bae.settings.get()`。两个接口都只读，只包含本插件声明的项。修改返回的对象不会回写。

**设置以明文保存在本机，请勿存放密钥、令牌或密码。** 每个插件在 `plugins.json` 旁的 `plugin-settings/<id>.json` 单独保存。设置不会随工程、协作或皮肤导出传递。更新、卸载后保留本机数据。无效值回退到默认值。已移除的键会保留，恢复默认只重置当前项。

## 声明需要的权限

```toml
schema_version = 1

[plugin]
id = "com.example.nodes"
version = "1.0.0"
name = "Nodes"
license = "Apache-2.0"
api = "1.2"
host = ">=0.2.18"

[permissions]
project = "write"
storage = true
effects = true
render = true

[[panel]]
id = "nodes"
name = "Nodes"
page = "index.html"
```

只声明用到的权限。安装时用户可以看到它们。`project` 默认 `"read"`，用 `"none"` 关闭工程访问。`"write"` 允许修改工程，包括写表达式。其余开关默认关闭。`render` 用于看画面，`effects` 用于定义效果和端口着色器，`storage` 用于私有数据。网络默认关闭，`network` 只能逐个声明获准的 HTTPS 来源。网页脚本始终来自包内。宿主逐次核对权限，停用、卸载、更新后旧页面的请求失效。

## 读工程、时间和相机

除 `on` 和常量外，以下调用都返回 Promise。路径都是工程内的对象路径。用 `await bae.query(name, params)` 读取下表各项。

| name | params | 返回值 |
|---|---|---|
| `selection.get` | 省略 | 当前合成 `comp`、当前时间 `time`、`layers`、`effects`、`properties`、`keyframes`、`project_items` 等。没有当前合成时 `comp`、`time` 为空 |
| `comp.list` | 省略 | 合成路径数组 |
| `comp.get` | `{comp}` | `path`、`name`、`width`、`height`、`pixel_aspect`、`frame_rate`、`duration`、`work_area`、`bg_color`、`display_start` |
| `comp.layers` | `{comp}` | 按时间轴顺序列出的图层路径 |
| `prim.get` | `{path, include_defaults: false}` | 对象类型、`children` 子项名、`attributes` 属性表、引用和来源。文件只给文件名，隐藏扩展私有字段 |
| `property.get` | `{path, attr, time}` | `value` 是此刻的求值，`raw` 是原始属性，含关键帧表、插值、时间缓动、空间切线及表达式。没有写过时 `raw` 可能为空。`key_time` 是换算好的写键时间 |
| `properties.get` | `{items: [{path, attr, time}, …]}` | 一次查 1 到 512 项，按传入顺序返回各项的 `property.get` 结果。任一项失败则整批报错 |
| `camera.get` | `{comp, time}` | `position`、`view`、`projection` 和相机图层 `layer`。默认相机没有图层 |

所有时间参数均为整数 flicks，一秒为 `bae.SECOND`（705600000）。网页和脚本都提供这个常量。查询传合成时间，写键或读原始关键帧表时用属性自己的时间，例如移动或变速后的图层时间。播放用 `await bae.play()`，暂停用 `await bae.pause()`，跳到 0.1 秒用 `await bae.seek(bae.SECOND / 10)`。这三个操作需要工程读取权限，不进入撤销历史。

属性值有 `type` 和 `value`。例如从 `prim.get` 的子项找到蒙版后，给 `property.get` 传蒙版路径、`attr: "path"` 和合成时间，`value.value` 就是贝塞尔路径。效果的参数 1 对应 `param:0001`。

```text
合成画面                                  相机空间（俯视）
(0,0) ──────── +X，向右                    相机 ●────────► +Z，朝画面
  │         │                                 ╲      │
  │   中心   │                                  ╲     │ 投影平面
  ▼         │                                   ╲    │
 +Y，向下 ───┘                                    ╲   │
```

矩阵按列主序排列，点写成列向量。先以 4×4 的 `view` 乘世界点 `[x,y,z,1]`，再以 3×3 的 `projection` 乘相机坐标 `[X,Y,Z]`。结果的前两项分别除以第三项，得到合成像素位置。相机后方和投影分母为零的点不要绘制。矩阵数组下标是 `列号 × 行数 + 行号`，从 0 开始。

## 订阅与外观

`bae.on(name, callback)` 返回取消订阅的函数。注册成功先送当前状态，以后同一类变化每个界面帧最多送一次。隐藏时暂停通知，再次显示时补一次当前状态。工程相关事件需要读取权限。

| 事件 | 回调参数 |
|---|---|
| `selectionChanged` | 和 `selection.get` 相同。只移动播放头请订阅下一项 |
| `timeChanged` | `{comp, time, playing}` |
| `projectChanged` | `{revision, full}`。`full` 为真时重新读取所需状态 |
| `appearanceChanged` | `{language, colors, radius, fontSize, density}`。`language` 是语言标签，`radius` 是控件圆角，`fontSize` 是正文字号，两者以逻辑像素计。`density` 是界面缩放倍数。也可用 `await bae.appearance()` 读取 |

`colors` 里的值均为十六进制网页颜色。面板底色用 `background`，分区用 `surface`，输入框用 `field`，分隔线用 `border`。正文、次要文字和强调色分别为 `text`、`textDim`、`accent`，悬停和选中用 `hover`、`selected`，警告和错误用 `warning`、`error`。

## 批量编辑与拖动

`bae.run(steps)` 需要 `project = "write"`。每批 1 到 4096 条命令，整个 JSON 请求含包装最多 1 MiB。按顺序返回各命令的结果数组。失败则整批不提交，成功在历史中记面板名称，一次撤销。

```js
const {layers} = await bae.query("selection.get")
if (layers.length > 1) {
  await bae.run(layers.slice(1).map((layer, i) => ({
    id: "layer.shift_time",
    params: {layers: [layer], delta: bae.SECOND / 10 * (i + 1)}
  })))
}
```

拖动从 `await bae.drag("begin")` 开始，每次 `await bae.drag("update", steps)` 都从按下时的原始状态预览。传完整的绝对值。松开调用 `await bae.drag("end")`，也可在第二个参数给最后一批。只有最后一批进入历史。`await bae.drag("cancel")`、Esc、隐藏、卸载或换工程会撤回预览。已有用户或其他扩展在拖动时，后来的请求收到 `busy`。

## 看画面

`await bae.preview(element, spec, over)` 把网页元素所在的矩形让给 BAE。每个面板有一个原生预览区，画面等比居中。网页菜单要盖在它上面，把菜单元素放在第三个参数的数组里，最多 16 个。改变布局后可以再次调用。`await bae.preview(null)` 收回区域。画面由 BAE 的预览渲染器绘制，网页拿不到纹理句柄。

```js
const {layers} = await bae.query("selection.get")
if (layers.length) {
  const spec = {layer: layers[0], maxSide: 512, transparent: true}
  await bae.preview(document.querySelector("#preview"), spec)
  const image = await bae.frame(spec)
  const firstPixel = image.data.slice(0, 4)
}
```

- `spec` 的 `comp`、`layer`、`effect` 三选一。都省略时用当前合成。图层和效果使用图层查看器的独立画布。`effect` 默认包含这个效果，`before: true` 看它之前，`after: true` 看它之后。
- `time` 可指定合成时间，原生画面省略时跟随播放头。`maxSide` 是最长边上限，1 到 2048，默认 512。复用预览的整数降采样倍率，实际尺寸可能更小。`transparent` 默认关闭，透明部分合到黑底。
- 播放期间，每个面板的原生预览和像素请求合计每秒最多提交 12 次。主预览掉帧或速度跟不上时暂停提交，恢复平稳半秒后继续。
- 对图层或效果，可传 `wgsl` 作为最后一个临时像素节点。只在该预览中使用，无参数表，额外需要 `effects = true`。
- 要实际像素时才用 `await bae.frame(spec)`。它在主预览之后排队，以二进制回传非预乘 RGBA8，结果为 `ImageData`，最大 2048 × 2048 × 4 字节。每面板保留最新像素请求，旧请求收到 `cancelled`。不要依赖逐帧送达。

## 定义工程效果

需要 `effects = true` 和工程写权限。参数表与[声明式效果](quickstart.md)相同，入口为 `pixel`，着色器读取预乘输入。定义成功后返回 `match_name`，可交给普通的效果命令。

```js
const match_name = await bae.defineEffect({
  id: "gain", name: "Gain",
  param: [{id: 1, key: "amount", name: "Amount", type: "float",
           default: 1, range: [0, 2]}],
  wgsl: "fn pixel(c: vec4<f32>, p: BaePixel) -> vec4<f32> { return vec4<f32>(c.rgb * params.amount, c.a); }"
})
const {layers} = await bae.query("selection.get")
if (layers.length) await bae.run([{id: "effect.apply", params: {layers, match_name}}])
```

`match_name` 只取决于扩展编号和 `id`，重装或换电脑保持一致，长不超过 31 字节。撞名会报错。用同一个 `id` 更新定义会同时更新本工程的所有实例，单独一步撤销。参数按数字编号匹配，值、关键帧和表达式保留，移除的参数加回来还能读到。改变类型请用新编号。

效果名和参数名各不超过 31 个 UTF-16 单元，参数编号 1 到 9999999。单个定义的 JSON 连同扩展编号最多 256 KiB，每工程至多 64 份、共 1 MiB。定义随 `.bae` 保存，`.aep` 通过 XMP 携带。接收方的 BAE 重新检查着色器，即使未安装作者的扩展也能加载效果。AE 本身不会执行 BAE 着色器。着色器必须通过市场相同的编译和循环上限检查。

## 保存私有数据与用户选择的文件

- `await bae.store.set(key, value, scope)` 保存 JSON。`get(key, scope)` 读取，缺失返回 `undefined`，与保存的 `null` 有别。`remove(key, scope)` 删除。三者都在 `bae.store` 上，均需 `storage = true`。
- 省略 `scope` 跟工程，传图层路径或效果路径跟实例。读写还需对应的工程权限。写入可撤销，协作按键合并。宿主从安装包取扩展编号，扩展之间互相隔离。`scope = "local"` 只保存在本机，不改工程。
- 键限 1 到 64 位 ASCII 字母、数字和 `._-`。每个扩展每处至多 256 键，JSON 值共 256 KiB，同一扩展在整个工程里合计最多 1 MiB。保存 `.aep` 时，所有扩展的私有数据合计最多 4 MiB，超过时会报告触及上限的扩展编号。效果定义单独计数。电脑设置每扩展 256 键，整个 JSON 对象最多 64 KiB。
- `await bae.openFile()` 需要 `filesystem = ["read:user-picked"]`，返回 `{name, bytes}`，其中 `bytes` 是 ArrayBuffer。`await bae.saveFile(name, bytes)` 需要 `"write:user-picked"`，接受 ArrayBuffer 或类型化数组，成功返回 `true`。文件名只传建议名称，最多 255 个 UTF-8 字节。每次都经系统选择框，用户取消返回 `null`。单文件最多 16 MiB，不提供系统路径。建议名和最终文件名都不能指向可执行程序、脚本、快捷方式、安装包或磁盘映像，例如 .exe、.ps1、.lnk、.app、.command、.pkg、.dmg。检查不区分大小写。
- 失败时 Promise 拒绝，`error.code` 可为 `permission`、`invalid`、`limit`、`busy`、`cancelled`、`unavailable` 或 `shader`。着色器报错在可定位时给出从 1 开始的 `line` 和 `column`。

## 可调用的完整命令表

只有内置模型命令可以进入审核，宿主还会检查参数和值。普通属性与脚本共用属性表，允许数字、向量、数值列表、可动画时间、开关、颜色、路径和有效枚举值。这包括修剪路径、星形与多边形、圆角、中继器、虚线、渐变点、文字动画和范围选择器、摄像机、灯光、音频电平、材质选项及数值效果参数。源文字可写表达式，编辑文字本身用文字命令。

批量操作、关键帧和粘贴内容逐项检查。普通属性命令不开放含 `file:`、`proxy`、`font`、`extension:` 或 `ae:` 的属性，也不允许改锁定状态和对象类别。字体传名称和字重，缺失时由 BAE 按现有规则处理。禁止字体路径和内嵌数据。表达式在受限引擎中求值。未列出的命令不开放。

| 放行 | 不放行 | 为什么 |
| --- | --- | --- |
| — | `ae.import` | 涉及文件、外部数据、跟踪或渲染。 |
| — | `ai.import` | 涉及文件、外部数据、跟踪或渲染。 |
| — | `asset.relink`、`asset.set_file`、`asset.set_files` | 涉及文件、外部数据、跟踪或渲染。 |
| `attr.bake_expression`、`attr.clear`、`attr.constrain`、`attr.set`、`attr.set_animated`、`attr.set_at`、`attr.set_expression`、`attr.set_expressions`、`attr.set_many` | — | 表达式由受限引擎求值，设值、烘焙和批量编辑逐项检查属性和值。 |
| — | `audio.create_amplitude_layer` | 涉及文件、外部数据、跟踪或渲染。 |
| `camera.create_orbit_null`、`camera.create_stereo_rig`、`camera.set_settings` | — | 相机和立体绑定只在工程中生效，表达式使用受限引擎。 |
| — | `camera_tracker.attach`、`camera_tracker.record` | 涉及文件、外部数据、跟踪或渲染。 |
| `comp.create`、`comp.create_from_items`、`comp.crop`、`comp.insert_time`、`comp.lift_work_area`、`comp.set_poster_time`、`comp.set_settings`、`comp.set_switch`、`comp.set_work_area`、`comp.trim_to_work_area` | — | 只编辑合成及其范围。 |
| `content.delete`、`content.duplicate`、`content.reorder` | `content.paste` | 复制只能从本工程取源，伴随编辑逐项验证。外部粘贴能带任意属性。 |
| — | `data.create_keyframes` | 涉及文件、外部数据、跟踪或渲染。 |
| `effect.apply`、`effect.duplicate`、`effect.remove`、`effect.remove_all`、`effect.reorder`、`effect.reset`、`effect.set_enabled`、`effect.set_masks` | `effect.apply_preset`、`effect.paste`、`effect.renumber_params` | 可应用已登记效果、管理实例、按顺序引用同层蒙版。禁止预设文件、任意效果树和重编参数号。 |
| — | `essential.add`、`essential.add_comment`、`essential.add_group`、`essential.move`、`essential.remove`、`essential.rename`、`essential.replace_media` | 引用未限制的属性或资源。 |
| `folder.create` | — | 工程内的领域命令，不引入文件或外部状态。 |
| — | `footage.interpret` | 涉及文件、外部数据、跟踪或渲染。 |
| `item.delete`、`item.duplicate`、`item.move` | `item.consolidate`、`item.import`、`item.import_photoshop`、`item.import_replace_usage`、`item.new`、`item.paste`、`item.reduce`、`item.reload_files`、`item.reload_photoshop`、`item.remove_unused`、`item.replace_file`、`item.replace_usage`、`item.replace_with_precomp`、`item.set_metadata`、`item.set_proxy`、`item.set_proxy_enabled` | 仅移动、复制、删除现有项目，排除导入、代理、重链接和全工程清理。 |
| `key.delete`、`key.ease`、`key.edit`、`key.exponential_scale`、`key.move`、`key.paste`、`key.paste_many`、`key.remove`、`key.reverse`、`key.set`、`key.set_interpolation` | — | 键、键组和粘贴逐项验证属性、值和对象结构，不接表达式。 |
| `layer.apply_scene_edits`、`layer.auto_orient`、`layer.create`、`layer.create_3d_instance`、`layer.create_many`、`layer.delete`、`layer.duplicate`、`layer.freeze_frame`、`layer.freeze_on_last_frame`、`layer.null_controllers`、`layer.precompose`、`layer.reorder`、`layer.replace_source`、`layer.sequence`、`layer.set_attr`、`layer.set_name`、`layer.set_parent`、`layer.set_track_matte`、`layer.shift_time`、`layer.slip`、`layer.solo_only`、`layer.split`、`layer.styles`、`layer.time_remap`、`layer.time_reverse`、`layer.time_stretch`、`layer.trim`、`layer.unprecompose` | `layer.add_artwork`、`layer.convert_to_editable_text`、`layer.create_mesh`、`layer.create_shapes_from_vector`、`layer.paste`、`layer.paste_artwork`、`layer.set_model_clip` | 只在工程内操作。禁贴序列化状态、图稿、模型或带外部字体的文字，样式只许增删、显示和转换。 |
| `light.control_with_camera`、`light.set_settings` | `light.create_environment_background` | 只编辑已有参数或相机联动，不引入环境资源。 |
| `marker.add`、`marker.delete`、`marker.edit`、`marker.lock`、`marker.move`、`marker.update_from_source` | — | 写入静态标记字段，不访问标记中的链接。 |
| `mask.create` | `mask.auto_trace` | 允许建蒙版，自动跟踪需要外部渲染数据。 |
| — | `opinion.move`、`opinion.move_up` | 涉及协作权限、版本历史或编辑目标。 |
| — | `package.collect`、`package.pack`、`package.scan`、`package.unpack` | 涉及文件、外部数据、跟踪或渲染。 |
| — | `paint.add_stroke`、`paint.extend_stroke`、`paint.set_span` | 涉及文件、外部数据、跟踪或渲染。 |
| `path.delete_vertex`、`path.edit_whole`、`path.insert_vertex`、`path.set_vertices` | — | 工程内的领域命令，不引入文件或外部状态。 |
| — | `prim.create`、`prim.delete`、`prim.move`、`prim.rename`、`prim.set_references` | 底层对象操作能绕过领域命令和属性限制。 |
| — | `project.set_settings`、`project.solids_folder` | 项目级设置和全局目标不属于面板编辑。 |
| — | `proposal.accept`、`proposal.reject`、`proposal.use_proposed` | 涉及协作权限、版本历史或编辑目标。 |
| — | `puppet.add_pin`、`puppet.delete_pins`、`puppet.set_mesh` | 涉及文件、外部数据、跟踪或渲染。 |
| — | `roto.freeze`、`roto.span`、`roto.stroke` | 涉及文件、外部数据、跟踪或渲染。 |
| — | `script.run` | 不得执行脚本。 |
| `shape.add`、`shape.add_dash`、`shape.add_item`、`shape.convert_to_path`、`shape.group`、`shape.remove_dash`、`shape.set_paint`、`shape.ungroup` | — | 工程内的领域命令，不引入文件或外部状态。 |
| `solid.set_settings` | — | 工程内的领域命令，不引入文件或外部状态。 |
| — | `sublayer.create`、`sublayer.merge`、`sublayer.set_edit_target` | 涉及协作权限、版本历史或编辑目标。 |
| `text.add_selector`、`text.animate`、`text.convert_kind`、`text.convert_orientation`、`text.create`、`text.create_animator`、`text.create_masks`、`text.create_shapes`、`text.per_character_3d`、`text.remove_animators`、`text.set_box`、`text.set_path`、`text.set_style`、`text.set_text` | `text.paste_formatting` | 只传字体名和字重，按现有规则处理缺失字体。拒绝路径、内嵌字体和粘贴外部格式。 |
| — | `tracker.add_point`、`tracker.apply`、`tracker.configure`、`tracker.create`、`tracker.record`、`tracker.record_stabilization`、`tracker.reset` | 涉及文件、外部数据、跟踪或渲染。 |
| `transform.separate_dimensions` | — | 工程内的领域命令，不引入文件或外部状态。 |
| — | `version.revert` | 涉及协作权限、版本历史或编辑目标。 |
| — | `vision.delete_unused_fills`、`vision.fill_layer`、`vision.reference_frame` | 涉及文件、外部数据、跟踪或渲染。 |
