# Replace the Pen and add viewer guides

[中文](viewer-tools.md) · BAE 0.2.18 · API 1.2

Install the [cubic B-spline Pen](../../plugins/examples/bspline), hold the Pen button and choose **B-Spline Pen**. Click to add a point, drag a circle to adjust the curve, click the first circle to close it or double-click to end an open path. A selected footage layer gets a mask. With nothing selected the Pen creates a shape layer. On a shape layer, use the existing mask or shape option.

Choose **Pen Tool** in the flyout or **BAE's Pen** under Preferences ▸ Previews ▸ Built-in Replacements ▸ Pen Tool to return to the built-in tool. The two controls share the selection. Installation leaves the current Pen in place. Project packages cannot register tools or guides.

## A straight-line Pen

Save the following as `bae-plugin.toml` and `tool.js` in one folder and use your own package ID. The market category is `tool/mask-path`. Only `path.pen` is available. The speed graph, transform and snapping categories are reserved.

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

## Events

Export a synchronous `onEvent(e)`. It receives values only, has no project object, commands, module loader, files or network, and runs on a separate thread. Events stay in order. Adjacent moves or drags within a gesture can be coalesced. Aim for 2 ms per drag event. An error, an invalid reply or three consecutive events over 50 ms switches the viewer back to the built-in Pen with an explanation. Committed points remain.

| Field | Meaning |
| --- | --- |
| `type` | `down`, `move`, `drag`, `up`, `doubleClick`, `key` or `cancel`. The last release of a double-click is delivered as `doubleClick` |
| `key` | Key name such as `Enter`. Escape, changing time, selecting another layer or switching tools cancels the gesture. On `cancel`, discard transient state. Other fields can be absent |
| `shift`, `alt`, `ctrl`, `meta` | Modifier flags. On macOS, `meta` means Command |
| `time` | Composition time in integer flicks. One second is `bae.SECOND` or 705600000. Write a tenth of a second as `bae.SECOND / 10` |
| `comp`, `layer`, `point` | Pointer in composition, layer and path-local pixels as `[x,y]`. Axes start at the top left and increase right and down. A shape origin may be centered |
| `to_screen` | Nine numbers in column-major order, a homogeneous 3×3 transform from path-local coordinates to physical screen pixels. Use it for 3D and nonuniform scales |
| `zoom`, `rotation` | Screen length in pixels and clockwise angle in degrees of a local X unit at the pointer |
| `path`, `controls` | Current path and matching private controls, omitted when unavailable |
| `hit` | String ID of the topmost handle under the pointer. The host tests screen size with the built-in vertex tolerance. Absent on a miss |

```js
function screen(m, [x, y]) {
    const w = m[2]*x + m[5]*y + m[8]
    return [(m[0]*x + m[3]*y + m[6])/w, (m[1]*x + m[4]*y + m[7])/w]
}
```

## Replies and storage

Return an object with optional fields. An empty object clears the marks. Set `cursor` to `default`, `crosshair`, `add`, `subtract` or `move`.

- `path` is a Bezier path. Supply equally long arrays of `[x,y]` for `vertices`, `in_tangents` and `out_tangents`. Each tangent is an offset from its vertex. The boolean `closed` joins the ends. Drag replies preview the path. Only an up, double-click or Enter reply commits a path. Each point or finished drag is one undo step. An animated path gets a keyframe at the current time.
- `controls` is JSON returned with a path. Add `storage = true` under `[permissions]`. Undo restores the path and its controls together. The host checks the extension, layer, tool, relative path, static value or key time, and actual geometry. Edits by other tools invalidate mismatched controls. Interpolated frames do not receive controls from neighboring keys. Each extension gets 256 keys and 256 KiB per scope including validation data, 1 MiB across the project. Exceeding storage rolls back the edit. Older editors can still use the ordinary path.
- `draw` is an ordered array of marks. Set `kind` and `points` on each. A `line` takes two points. A cubic `bezier` takes four absolute points in order from start through two controls to end. A `text` mark needs one point and a `text` string up to 128 bytes. A `point`, `circle` or `square` takes one center and an optional string `id` of 1–64 bytes. Optional `size` sets stroke width, diameter, side or font size in physical pixels from 1 to 128. BAE supplies the colors.
- Each package may provide up to 16 tools and 16 guides. Each script is limited to 128 KiB and a 16 MiB heap. Replies are limited to 4096 marks and 1 MiB. A path over 4096 vertices is rejected in full with an explanation. The preceding edit remains intact.

## Viewer guides

For a standalone guide, keep the plugin metadata and use only a `[[viewer_guide]]` block below it. Select the guide in **Choose Grid and Guide Options** in the Composition panel. Use the same marks with X and Y expressed as fractions of composition width and height in [0,1]. Guides require no scripts or permissions and never appear in exports.

```toml
[[viewer_guide]]
id = "center"
name = "Center Line"
draw = [{ kind = "line", points = [[0.5, 0.0], [0.5, 1.0]] }]
```

See [thirds and the golden ratio](../../plugins/examples/framing) and [portrait safe area](../../plugins/examples/portrait-safe). Set English names in the manifest and Chinese names in `locales/zh-CN.toml` under `[tool.corners]` or `[viewer_guide.center]`.
