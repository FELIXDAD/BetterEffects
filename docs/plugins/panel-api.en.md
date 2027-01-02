# Build an extension panel

[中文](panel-api.md) · BAE 0.2.19 · API 1.3

Choose **Window ▸ Extensions** to open a panel. You can dock it or let it float. Windows uses WebView2 and macOS uses WKWebView. Put the HTML entry point and scripts in the extension package. Load JavaScript with `<script src="panel.js"></script>`. The host provides `window.bae`. Panels have no Node.js, CEP objects or entry point for native code.

Follow the [market guide](market.en.md) to package and install an example locally, then choose its title from **Window ▸ Extensions**. The examples keep English names and descriptions in `bae-plugin.toml` and Chinese translations under `[plugin]` and `[panel.<id>]` in `locales/zh-CN.toml`. Only installed extensions can open web panels. BAE does not run pages found in the project directory or on `BAE_PLUGIN_PATH`.

| Menu title | Minimum versions | Try it |
|---|---|---|
| [Align positions](../../plugins/examples/panel-align/) | BAE 0.2.19, API 1.3 | Select two or more layers. Click **Align X** or **Align Y** to match the first selected layer. Undo restores the whole selection in one step. |
| [Node graph](../../plugins/examples/node-graph/) | BAE 0.2.18, API 1.2 | Select a layer and click **Apply graph**. Drag **Gain**, click **Invert** to bypass it and compare **Input** with **Output**. Click **Sample center** to read a pixel. The layer stores the connection. |
| [Stagger](../../plugins/examples/stagger/) | BAE 0.2.14, API 1.1 | Select two or more layers and click **Stagger by 0.1 s**. This example deliberately uses API 1.1 to show how an older panel still works with a newer host. |

## Offer settings in the plug-in market

Set `api = "1.3"` and `host = ">=0.2.19"` under `[plugin]`. Earlier hosts cannot read `[[setting]]`. Users open settings from the gear in **Plug-in Market ▸ Installed**. In **Align positions**, try changing **Offset** and turning on **Round to pixels** before clicking **Align X**.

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

Declare up to 40 controls in display order. Each nonempty `key` must be unique within the package and use only lowercase ASCII letters, digits and hyphens. Include `zh` and `en` in the name and optional one-sentence help. Additional language tags are welcome. Each entry requires a valid `default`.

| Type | Values and limits |
|---|---|
| `toggle` | `true` or `false` |
| `slider` | A finite number from `min` to `max` in positive increments of `step` from the minimum. The display `unit` is optional. |
| `choice` | A string from the control’s `options`, for example `options = [{value="a", name={zh="甲", en="A"}}]`. Each value must be unique. |
| `text` | Up to 256 Unicode characters |
| `color` | A hexadecimal RGB string such as `"#58A3FF"` |

```js
const settings = await bae.settings.get()
const stop = bae.settings.on(values => render(values.strength))
```

Use `await` in a panel. A subscriber gets the current snapshot, then a complete snapshot after each change. Hidden panels catch up when shown. Call `stop()` to unsubscribe. Script plug-ins read `bae.settings.get()` synchronously on each invocation. Both APIs expose only this plug-in’s declared keys. Edits to the returned object have no effect on user settings.

**BAE stores settings locally in plain text. Never store passwords, tokens or keys.** BAE writes `plugin-settings/<id>.json` beside `plugins.json` and keeps it across updates and uninstalls. Projects, collaboration and skin exports exclude these files. Invalid values fall back to their defaults. Restore Defaults resets current keys and preserves removed keys for a later version.

## Declare permissions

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

Request only the permissions you use. BAE shows them during installation and checks them on every call. Once a user disables, uninstalls or updates an extension, its old page loses access.

`project` defaults to `"read"`. Choose `"none"` to turn off project access or `"write"` to edit the project, including expressions. Other permissions default to off. Request `render` for pictures, `effects` for project effects and preview shaders, and `storage` for private data. List each permitted HTTPS origin separately in `network`. Even with network access, scripts must come from the package.

## Read the project, time and camera

The methods below return promises except for `on`, which returns an unsubscribe function. Paths identify objects in the project. Call `await bae.query(name, params)` with one of these names.

| name | params | Result |
|---|---|---|
| `selection.get` | Omit | Current `comp` and `time`, plus `layers`, `effects`, `properties`, `keyframes` and `project_items`. Without a current composition, `comp` and `time` are null. |
| `comp.list` | Omit | Array of composition paths |
| `comp.get` | `{comp}` | `path`, `name`, `width`, `height`, `pixel_aspect`, `frame_rate`, `duration`, `work_area`, `bg_color` and `display_start` |
| `comp.layers` | `{comp}` | Layer paths in timeline order |
| `prim.get` | `{path, include_defaults: false}` | Object type, child names in `children`, `attributes`, references and sources. BAE returns only the names of files and hides private extension attributes. |
| `property.get` | `{path, attr, time}` | `value` is the evaluated value. `raw` includes keyframes, interpolation, temporal ease, spatial tangents and expressions. It can be null for an unset property. Use `key_time` when writing a key. |
| `properties.get` | `{items: [{path, attr, time}, …]}` | Request 1–512 properties at once. Results match `property.get` in input order. Any failed item rejects the batch. |
| `camera.get` | `{comp, time}` | `position`, `view`, `projection` and the camera `layer`. The default camera has no layer. |

Use integer flicks for all times. Both panel and script APIs provide `bae.SECOND` (705600000). Queries take composition time. Raw keys and key edits use the property's time, which can differ for shifted or stretched layers. Start playback with `await bae.play()`, pause with `await bae.pause()` or jump to 0.1 seconds with `await bae.seek(bae.SECOND / 10)`. These calls require project read access and leave undo history unchanged.

Property values contain `type` and `value`. To read a mask, find its path under `children` with `prim.get`, then pass the path, `attr: "path"` and composition time to `property.get`. The Bézier path is in `value.value`. The first parameter of an effect uses `param:0001`.

```text
Composition pixels                     Camera space, top view
(0,0) ──────── +X right                camera ●────────► +Z toward image
  │         │                                  ╲      │
  │ center  │                                   ╲     │ projection plane
  ▼         │                                    ╲    │
 +Y down ───┘                                     ╲   │
```

Matrices are column-major and points are column vectors. Multiply the world point `[x,y,z,1]` by the 4×4 `view` matrix, then multiply camera coordinates `[X,Y,Z]` by the 3×3 `projection` matrix. Divide each of the first two components by the third to obtain composition pixels. Skip points behind the camera and points with a zero denominator. The zero-based array index is `column × row count + row`.

## Subscribe to changes and match the theme

`bae.on(name, callback)` returns a function that unsubscribes. Each subscription starts with the current state. After that, BAE sends each event at most once per UI frame. Hidden panels receive no events. When visible again, they receive the current state. Project events require read access.

| Event | Callback argument |
|---|---|
| `selectionChanged` | Same shape as `selection.get`. For playhead movement alone, subscribe to `timeChanged`. |
| `timeChanged` | `{comp, time, playing}` |
| `projectChanged` | `{revision, full}`. If `full` is true, reread the state you need. |
| `appearanceChanged` | `{language, colors, radius, fontSize, density}`. The language is a locale tag. Corner radius and body font size use logical pixels. Density is the UI scale factor. You can also call `await bae.appearance()`. |

`colors` contains hex web colors. Use `background` for the panel, `surface` for sections, `field` for inputs and `border` for dividers. Text uses `text` and `textDim`. Use `accent` for emphasis, `hover` and `selected` for control states, and `warning` and `error` for alerts.

## Batch edits and drags

`bae.run(steps)` requires `project = "write"`. Send 1–4096 commands in one request. The complete JSON envelope must fit in 1 MiB. The result array follows the command order. Failure rolls back the batch. Success creates one undo step labeled with the panel title.

```js
const {layers} = await bae.query("selection.get")
if (layers.length > 1) {
  await bae.run(layers.slice(1).map((layer, i) => ({
    id: "layer.shift_time",
    params: {layers: [layer], delta: bae.SECOND / 10 * (i + 1)}
  })))
}
```

Start a drag with `await bae.drag("begin")`. Each `await bae.drag("update", steps)` previews from the state at pointer down, so send complete absolute values. On release call `await bae.drag("end")`, optionally with the final steps as the second argument. Only the final batch enters history. Calling `await bae.drag("cancel")`, pressing Esc, hiding or uninstalling the panel, or switching projects discards the preview. If the user or another extension is already dragging, the next request fails with `busy`.

## Show a picture

Call `await bae.preview(element, spec, over)` to reserve the element's rectangle for BAE. Each panel can have one native preview. BAE centers the image and preserves its aspect ratio. To keep menus above it, pass up to 16 menu elements as an array in the third argument. Call again after changing the layout. Use `await bae.preview(null)` to release the rectangle. BAE draws the image with its preview renderer and keeps the texture handle private.

```js
const {layers} = await bae.query("selection.get")
if (layers.length) {
  const spec = {layer: layers[0], maxSide: 512, transparent: true}
  await bae.preview(document.querySelector("#preview"), spec)
  const image = await bae.frame(spec)
  const firstPixel = image.data.slice(0, 4)
}
```

- Choose one of `comp`, `layer` or `effect` in `spec`. Omit all three to use the current composition. Layers and effects use the Layer viewer's own canvas. An effect preview includes that effect by default. Use `before: true` for its input or `after: true` for its output.
- Supply `time` in composition time or omit it to follow the playhead in the native preview. `maxSide` limits the longer side to 1–2048 pixels and defaults to 512. Integer downsampling can yield a smaller image. With `transparent` off, the default, BAE composites over black.
- During playback, each panel shares a limit of 12 submissions per second between native previews and pixel requests. If the main preview slows down or drops frames, submissions pause until playback has been stable for half a second.
- For a layer or effect, pass `wgsl` to add a temporary final pixel shader. It applies only to that preview, has no parameter table and requires `effects = true`.
- Use `await bae.frame(spec)` only when you need pixel values. Requests queue behind the main preview. BAE transfers straight-alpha RGBA8 as binary data and returns `ImageData` with at most 2048 × 2048 × 4 bytes. Each panel keeps only the newest pixel request. Older ones fail with `cancelled`. Individual frames can be skipped.

## Define a project effect

Request `effects = true` and project write access. Use the same parameter table as a [declarative effect](quickstart.md). The `pixel` entry point receives premultiplied input. On success, use the returned `match_name` in ordinary effect commands.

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

Only the extension ID and the definition's `id` determine `match_name`. It stays the same across installations and computers, takes at most 31 bytes and fails on a collision. Reusing the same `id` updates all instances in this project in one undo step. Numeric parameter IDs preserve values, keys and expressions. Restoring a removed parameter recovers its data. Use a new ID when changing a parameter type.

Effect and parameter names each have a limit of 31 UTF-16 code units. Parameter IDs range from 1 to 9999999. One definition's JSON, including the extension ID, can occupy up to 256 KiB. A project can contain 64 definitions totaling at most 1 MiB. BAE saves them in `.bae` and carries them in `.aep` through XMP. On another computer BAE validates the shaders again and can use the effects without the authoring extension. After Effects itself cannot run these shaders. The market's compiler and loop limits apply.

## Store private data and work with user-selected files

- `await bae.store.set(key, value, scope)` stores JSON. `bae.store.get(key, scope)` returns `undefined` for a missing key, distinct from a stored `null`. `bae.store.remove(key, scope)` deletes it. All three require `storage = true`.
- Omit `scope` for project data or pass a layer or effect path to attach the key to that instance. These operations require matching project access. Writes support undo and merge by key during collaboration. BAE takes the extension ID from the installed package and separates each extension's data. `scope = "local"` keeps settings on this computer and leaves the project untouched.
- Keys use 1–64 ASCII letters, digits or `._-`. Per extension, each scope allows up to 256 keys and 256 KiB of JSON values. The project limit per extension is 1 MiB. Saving an `.aep` enforces 4 MiB across all extensions and reports the ID that went over the limit. Effect definitions count separately. Local settings allow 256 keys per extension with a 64 KiB limit on the complete JSON object.
- `await bae.openFile()` requires `filesystem = ["read:user-picked"]` and returns `{name, bytes}` with an `ArrayBuffer`. `await bae.saveFile(name, bytes)` requires `"write:user-picked"`, accepts an `ArrayBuffer` or typed array and returns `true` on success. Suggest a file name of up to 255 UTF-8 bytes. Both methods always open a system picker, return `null` on cancellation and limit each file to 16 MiB. The page never receives a system path. BAE checks both the suggested and the final name, ignoring case. Executables, scripts, shortcuts, installers and disk images such as `.exe`, `.ps1`, `.lnk`, `.app`, `.command`, `.pkg` and `.dmg` are blocked.
- Failed calls reject the promise. Possible `error.code` values are `permission`, `invalid`, `limit`, `busy`, `cancelled`, `unavailable` and `shader`. Shader diagnostics include one-based `line` and `column` when available.

## Complete command list

BAE checks each built-in model command and its parameter values. Property edits use the same schema as scripts. They accept numbers, vectors, numeric lists, animatable times, switches, colors, paths and valid enum values. This covers trim paths, stars and polygons, roundness, repeaters, dashes, gradient stops, text animators and range selectors, cameras, lights, audio levels, material options and numeric effect parameters. You can set an expression on Source Text. Use the text commands to edit the text itself.

BAE checks batch, keyframe and paste operations item by item. General property commands exclude names containing `file:`, `proxy`, `font`, `extension:` or `ae:`, as well as changes to lock state and object kind. Supply font names and weights. BAE uses its usual missing-font behavior and rejects paths and embedded font data. Expressions run in the restricted expression engine. Unlisted commands are unavailable.

| Allowed | Blocked | Reason |
| --- | --- | --- |
| — | `ae.import` | These require files, external data, tracking or rendering. |
| — | `ai.import` | These require files, external data, tracking or rendering. |
| — | `asset.relink`, `asset.set_file`, `asset.set_files` | These require files, external data, tracking or rendering. |
| `attr.bake_expression`, `attr.clear`, `attr.constrain`, `attr.set`, `attr.set_animated`, `attr.set_at`, `attr.set_expression`, `attr.set_expressions`, `attr.set_many` | — | Expressions use the restricted engine. Setting, baking and batch editing check each property and value. |
| — | `audio.create_amplitude_layer` | These require files, external data, tracking or rendering. |
| `camera.create_orbit_null`, `camera.create_stereo_rig`, `camera.set_settings` | — | Camera and stereo rigs stay in the project and use the restricted expression engine. |
| — | `camera_tracker.attach`, `camera_tracker.record` | These require files, external data, tracking or rendering. |
| `comp.create`, `comp.create_from_items`, `comp.crop`, `comp.insert_time`, `comp.lift_work_area`, `comp.set_poster_time`, `comp.set_settings`, `comp.set_switch`, `comp.set_work_area`, `comp.trim_to_work_area` | — | Only the composition and its ranges change. |
| `content.delete`, `content.duplicate`, `content.reorder` | `content.paste` | Duplication uses a source in this project and checks each edit. External pastes can carry arbitrary attributes. |
| — | `data.create_keyframes` | These require files, external data, tracking or rendering. |
| `effect.apply`, `effect.duplicate`, `effect.remove`, `effect.remove_all`, `effect.reorder`, `effect.reset`, `effect.set_enabled`, `effect.set_masks` | `effect.apply_preset`, `effect.paste`, `effect.renumber_params` | Apply registered effects, manage instances and reference masks on the same layer in order. Preset files, arbitrary effect trees and parameter renumbering are blocked. |
| — | `essential.add`, `essential.add_comment`, `essential.add_group`, `essential.move`, `essential.remove`, `essential.rename`, `essential.replace_media` | These can reference unrestricted properties or resources. |
| `folder.create` | — | These edits stay in the project and introduce no files or external state. |
| — | `footage.interpret` | These require files, external data, tracking or rendering. |
| `item.delete`, `item.duplicate`, `item.move` | `item.consolidate`, `item.import`, `item.import_photoshop`, `item.import_replace_usage`, `item.new`, `item.paste`, `item.reduce`, `item.reload_files`, `item.reload_photoshop`, `item.remove_unused`, `item.replace_file`, `item.replace_usage`, `item.replace_with_precomp`, `item.set_metadata`, `item.set_proxy`, `item.set_proxy_enabled` | Panels can move, duplicate or delete existing items. Import, proxies, relinking and project cleanup stay with the host. |
| `key.delete`, `key.ease`, `key.edit`, `key.exponential_scale`, `key.move`, `key.paste`, `key.paste_many`, `key.remove`, `key.reverse`, `key.set`, `key.set_interpolation` | — | BAE checks properties, values and object structure for every key, group and paste. Expressions are excluded. |
| `layer.apply_scene_edits`, `layer.auto_orient`, `layer.create`, `layer.create_3d_instance`, `layer.create_many`, `layer.delete`, `layer.duplicate`, `layer.freeze_frame`, `layer.freeze_on_last_frame`, `layer.null_controllers`, `layer.precompose`, `layer.reorder`, `layer.replace_source`, `layer.sequence`, `layer.set_attr`, `layer.set_name`, `layer.set_parent`, `layer.set_track_matte`, `layer.shift_time`, `layer.slip`, `layer.solo_only`, `layer.split`, `layer.styles`, `layer.time_remap`, `layer.time_reverse`, `layer.time_stretch`, `layer.trim`, `layer.unprecompose` | `layer.add_artwork`, `layer.convert_to_editable_text`, `layer.create_mesh`, `layer.create_shapes_from_vector`, `layer.paste`, `layer.paste_artwork`, `layer.set_model_clip` | Edits stay in the project. Serialized state, artwork, models and text carrying external fonts are blocked. Styles support add, remove, show and convert. |
| `light.control_with_camera`, `light.set_settings` | `light.create_environment_background` | Edit existing parameters or link a camera without importing environment assets. |
| `marker.add`, `marker.delete`, `marker.edit`, `marker.lock`, `marker.move`, `marker.update_from_source` | — | These edit static marker fields without following links. |
| `mask.create` | `mask.auto_trace` | Creating a mask stays in the project. Auto-trace needs external render data. |
| — | `opinion.move`, `opinion.move_up` | These affect collaboration rights, version history or edit targets. |
| — | `package.collect`, `package.pack`, `package.scan`, `package.unpack` | These require files, external data, tracking or rendering. |
| — | `paint.add_stroke`, `paint.extend_stroke`, `paint.set_span` | These require files, external data, tracking or rendering. |
| `path.delete_vertex`, `path.edit_whole`, `path.insert_vertex`, `path.set_vertices` | — | These edits stay in the project and introduce no files or external state. |
| — | `prim.create`, `prim.delete`, `prim.move`, `prim.rename`, `prim.set_references` | Low-level object operations could bypass command and property restrictions. |
| — | `project.set_settings`, `project.solids_folder` | Project-wide settings and global destinations are outside panel editing. |
| — | `proposal.accept`, `proposal.reject`, `proposal.use_proposed` | These affect collaboration rights, version history or edit targets. |
| — | `puppet.add_pin`, `puppet.delete_pins`, `puppet.set_mesh` | These require files, external data, tracking or rendering. |
| — | `roto.freeze`, `roto.span`, `roto.stroke` | These require files, external data, tracking or rendering. |
| — | `script.run` | Panels cannot launch scripts. |
| `shape.add`, `shape.add_dash`, `shape.add_item`, `shape.convert_to_path`, `shape.group`, `shape.remove_dash`, `shape.set_paint`, `shape.ungroup` | — | These edits stay in the project and introduce no files or external state. |
| `solid.set_settings` | — | These edits stay in the project and introduce no files or external state. |
| — | `sublayer.create`, `sublayer.merge`, `sublayer.set_edit_target` | These affect collaboration rights, version history or edit targets. |
| `text.add_selector`, `text.animate`, `text.convert_kind`, `text.convert_orientation`, `text.create`, `text.create_animator`, `text.create_masks`, `text.create_shapes`, `text.per_character_3d`, `text.remove_animators`, `text.set_box`, `text.set_path`, `text.set_style`, `text.set_text` | `text.paste_formatting` | Use font names and weights with normal fallback. Paths, embedded fonts and pasted external formatting are blocked. |
| — | `tracker.add_point`, `tracker.apply`, `tracker.configure`, `tracker.create`, `tracker.record`, `tracker.record_stabilization`, `tracker.reset` | These require files, external data, tracking or rendering. |
| `transform.separate_dimensions` | — | These edits stay in the project and introduce no files or external state. |
| — | `version.revert` | These affect collaboration rights, version history or edit targets. |
| — | `vision.delete_unused_fills`, `vision.fill_layer`, `vision.reference_frame` | These require files, external data, tracking or rendering. |
