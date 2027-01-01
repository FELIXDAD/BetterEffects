# 在查看器里换钢笔和添加构图辅助

[English](viewer-tools.en.md) · BAE 0.2.18 · API 1.2

安装[三次 B 样条钢笔](../../plugins/examples/bspline)后，长按工具栏的钢笔并选择“B 样条钢笔”。单击加点，拖圆圈改控制点，点第一个控制点闭合，双击结束开放路径。选择素材层会画蒙版，未选层会新建形状图层。选中形状图层时沿用工具栏的蒙版或形状选项。

在钢笔列表选回“钢笔工具”，或在“首选项 ▸ 预览 ▸ 内置替代 ▸ 钢笔工具”选择“BAE 自己的”。两处共用一个选择。安装扩展不会自行替换钢笔，工程里的包不能登记工具或辅助。

## 写一个只画直线的钢笔

把下面两段分别存到同一个目录的 `bae-plugin.toml` 和 `tool.js`，清单中的编号换成自己的。市场分类为 `tool/mask-path`。当前只开放 `path.pen`。速度曲线、变换手柄、对齐吸附的分类留作以后使用。

```toml
schema_version = 1

[plugin]
id = "org.example.pen"
name = "Corner Pen"
version = "1.0.0"
license = "Apache-2.0"
api = "1.2"
host = ">=0.2.18"

[permissions]
project = "write"

[[tool]]
id = "corners"
name = "Corner Pen"
replaces = "path.pen"
entry = "tool.js"
```

```js
export function onEvent(e) {
    if (e.type === "cancel") return {}
    const draw = [{ kind: "circle", id: "tip", points: [e.point], size: 8 }]
    if (e.type !== "up") return { draw, cursor: "crosshair" }

    const path = e.path ?? { vertices: [], in_tangents: [], out_tangents: [], closed: false }
    path.vertices.push(e.point)
    path.in_tangents.push([0, 0])
    path.out_tangents.push([0, 0])
    return { draw, path }
}
```

## 事件

每个模块导出同步函数 `onEvent(e)`。函数只接收值，不能导入其他模块、访问文件和网络、调用宿主命令或直接读写工程。运行在独立线程，事件按顺序送达，同一手势相邻的移动或拖动可合并。以每次拖动 2 毫秒内完成为目标。出错、返回非法数据或连续三次超过 50 毫秒时，BAE 提示原因并切回内置钢笔，保留已经落下的点。

| 字段 | 含义 |
| --- | --- |
| `type` | `down`、`move`、`drag`、`up`、`doubleClick`、`key`、`cancel`。双击最后一次松开发 `doubleClick` |
| `key` | 按键名称，例如 `Enter`。Esc、切换工具、图层或时间会取消未提交的手势。收到 `cancel` 时清理临时状态即可，其余字段可省略 |
| `shift`、`alt`、`ctrl`、`meta` | 修饰键状态，`meta` 表示 Mac 的 Command |
| `time` | 合成时间，整数 flicks。每秒 `bae.SECOND` 即 705600000，0.1 秒写 `bae.SECOND / 10` |
| `comp`、`layer`、`point` | 同一指针在合成、图层、路径局部空间的像素坐标 `[x,y]`。左上为原点，向右、向下为正。形状的原点可以在图层中心 |
| `to_screen` | 路径局部到屏幕物理像素的 3×3 齐次矩阵，9 个数，列主序。三维图层和非等比缩放用它投影 |
| `zoom`、`rotation` | 指针处沿局部 X 轴一个单位的屏幕像素长度和顺时针角度（度） |
| `path`、`controls` | 当前路径与本工具匹配的自有数据，缺少时省略 |
| `hit` | 指针下最上方手柄的字符串编号，未命中则省略。宿主按屏幕大小和自带顶点的拾取容差判断 |

```js
function screen(m, [x, y]) {
    const w = m[2]*x + m[5]*y + m[8]
    return [(m[0]*x + m[3]*y + m[6])/w, (m[1]*x + m[4]*y + m[7])/w]
}
```

## 返回值与保存

返回对象，各字段可省。空对象清除绘制。光标 `cursor` 取 `default`、`crosshair`、`add`、`subtract` 或 `move`。

- `path` 为普通贝塞尔路径，`vertices`、`in_tangents`、`out_tangents` 三组 `[x,y]` 等长。切线是相对所属顶点的偏移。布尔值 `closed` 表示闭合。拖动只预览，松开、双击或 Enter 返回的路径才提交。每落一个点或完成一次拖动是一步撤销。路径已开关键帧时，在当前时间写键。
- `controls` 是随路径一起保存的 JSON，需在 `[permissions]` 下再写 `storage = true`。路径和控制点一起撤销。宿主按扩展、图层、工具、相对路径、静态值或关键帧、实际几何核对，路径被改过就不给旧控制点。在两个关键帧之间也不给旧控制点。每处每扩展最多 256 键、合计 256 KiB，含宿主的校验数据，整个工程每扩展共 1 MiB。存不下时整步撤回。旧版编辑器可使用普通路径。
- `draw` 是按顺序绘制的图元数组。每项给 `kind` 和 `points`。直线 `line` 要两个点，三次贝塞尔 `bezier` 要四个绝对位置（起点、两个控制点、终点），`text` 要一个点和最多 128 字节的 `text`。点 `point`、圆 `circle`、方块 `square` 给一个中心，可附 1 至 64 字节的字符串 `id`。可选 `size` 是 1 至 128 屏幕像素的线宽、直径、边长或字号。颜色由 BAE 提供。
- 每包最多各 16 个工具和辅助，单个脚本最多 128 KiB，堆 16 MiB。一次最多画 4096 项，回包最多 1 MiB。路径超过 4096 个顶点会被整体拒收并提示原因，上次提交不变。

## 添加构图辅助

只画构图线时，保留 `[plugin]` 部分，下面只需 `[[viewer_guide]]`。在合成窗口的“网格和参考线选项”中勾选即可。辅助使用同一套图元，`points` 的横纵坐标分别是合成宽高的比例，范围 0 到 1。无需脚本或授权，只在屏幕上画，导出不带辅助线。

```toml
[[viewer_guide]]
id = "center"
name = "Center Line"
draw = [{ kind = "line", points = [[0.5, 0.0], [0.5, 1.0]] }]
```

完整示例见[三分线和黄金比例](../../plugins/examples/framing)、[竖屏安全框](../../plugins/examples/portrait-safe)。中英文名称分别写在清单和 `locales/zh-CN.toml` 的 `[tool.corners]` 或 `[viewer_guide.center]` 下。
