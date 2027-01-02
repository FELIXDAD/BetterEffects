# Ship presets, language packs and Agent skills

BetterEffects 0.2.18 reads these packages using manifest API 1.2. The [marketplace](market.en.md) handles inspection, installation and updates. Data files need no script entry point or project write permission. Enabling a package adds its entries to the menus below. Disabling or removing it takes them out again.

## Try a composition preset

From the repository root, run `python3 plugins/examples/data/make.py examples-out` with a new output directory. This creates 14 independent packages. Each has a manifest and simplified Chinese labels.

The composition preset uses this complete `bae-plugin.toml`.

```toml
schema_version = 1

[plugin]
id = "org.example.data-composition-preset"
version = "1.0.0"
name = "Studio composition-preset"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"

[[data]]
id = "studio"
name = "Square 25"
kind = "composition-preset"
file = "studio.json"
```

Place `studio.json` beside the manifest.

```json
{"width":1080,"height":1080,"fps":25,"pixel_aspect":1}
```

Put the translated name in `locales/zh-CN.toml`.

```toml
[data.studio]
name = "方形 25"
```

Run `bae plugin info examples-out/composition-preset --json` to inspect the package, then `bae plugin install examples-out/composition-preset`. Choose **Square 25** in Composition Settings. To remove the example, run `bae plugin remove org.example.data-composition-preset`.

## File declarations

A package can have up to 256 `[[data]]` tables. Each requires `id`, `name`, `kind` and `file`. You can also set `description` and a marketplace `category`.

- Start each ID with a lowercase ASCII letter. Use lowercase letters, digits, hyphens and underscores after that. IDs must be unique in the package and at most 64 bytes long.
- Give each entry a printable name of 1–128 characters. Use UTF-8 for text.
- Use paths relative to the package root, with `/` separators. Files must stay inside the package.
- The marketplace and the installer use the same readers. If an entry fails, check the reported file for missing data, an invalid extension, malformed contents or a size violation.

The [example generator](../../plugins/examples/data/make.py) includes the complete contents of each file. The default limit is 256 KiB per file. See [media and tutorials](market-footage.en.md) for graphics, pictures, video, sound effects, music, models and practice projects.

| `kind` | File | Where to use it | Contents and limits |
| --- | --- | --- | --- |
| `workspace` | `studio.json` | Window › Workspace | Start at the dock layout's `root`. A `frame` has an `id`, `tabs` and a zero-based `active` index. A `split` has an `axis`, 2–64 `children` and a positive weight in `sizes` for each child. Include up to 128 distinct panels. Omit floating and closed panels. |
| `keymap` | `studio.txt` or `studio.json` | Keyboard Shortcuts › Preset | Use JSON with `kind` set to `bae-keyboard-shortcuts`, `version` set to 1 and `keymap` set to `ae`. Record changes in `add` or `remove`. Use actions without arguments. |
| `composition-preset` | `studio.json` | Composition Settings › Preset | `width` and `height` in pixels (1–30000), `fps` (1–999) and `pixel_aspect` (0.01–100). |
| `output-preset` | `studio.json` | Render Queue › Output Module templates | A built-in `format` such as `png`, an `alpha` boolean and `mbps` in megabits per second (0.01–10000). |
| `brush` | `studio.json` | Brushes | `diameter` in pixels (1–2500), `angle` in degrees, `roundness` (1–100%), `hardness` and `minimum_size` (0–100%), `spacing` (1–1000%). Supply five integers from 0 to 4 in `dynamics`. Zero turns a control off. |
| `lut` | `.cube`, `.spi1d` or `.spi3d` | Effect Controls › Apply Color LUT | The menu starts with **Choose File…** for local files, then lists installed LUTs. Selecting one embeds it in the project. Limit 16 MiB. |
| `essential-graphics` | `studio.mogrt` | Effects & Presets | Include an `.aegraphic` with a top-level `.aep`. BAE imports a copy into the current project as a composition. Undo once to remove the import. Keep both compressed and uncompressed sizes within 30,000,000 bytes. The collected project can contain up to 4096 entries totaling at most 30,000,000 bytes. |
| `language` | `studio.json` | Preferences › Appearance › Language | Set `category` to the language code, such as `it`. Map English strings to translations. Missing strings fall back to English. Preserve the names and counts of placeholders such as `{n}`. This release accepts left-to-right packs only and reserves `en` and `zh-CN`. Limit 20000 strings and 1 MiB. |
| `plugin-names` | `studio.json` | Effect Controls › parameter labels | Use `bae-personal-effect-labels` version 1. Match the effect's `matchName`, parameter ID and original text. Translate labels and descriptions only. Keep vendor and effect names unchanged. Personal entries take priority. Users can turn translations off. Limit 1 MiB. |
| `easing` | `studio.json` | Keyframe Assistant or right-click an easing button in the Graph Editor | Supply two objects, incoming then outgoing. `speed` is the change in property units per second, with magnitude at most one billion. `influence` is 0.1–100%. |
| `expression` | `studio.txt` | Expression Language Menu › Installed Expressions | Provide the expression itself. Installation checks syntax. Selecting the entry inserts the text. |
| `text-style` | `studio.json` | Character › Text Styles | Specify at least one of the fields below. |
| `palette` | `studio.json` | Color Picker and Gradient Editor | `stops` contains 2–32 arrays of `[position, red, green, blue]`, all values from 0 to 1. Positions must increase strictly. Set `radial` to `true` for a radial gradient. The default is linear. |

If an active workspace or shortcut preset is disabled, BAE restores the previous selection and keeps any edits in a personal preset. Menus for easing, expressions, text styles, LUTs and gradient palettes offer scrolling and search above 12 entries. Search by name or category and press Enter to select the first match.

## Text styles

This example adds a stroke, shifts the baseline up two pixels and narrows the characters.

```json
{"stroke":true,"stroke_color":[0.1,0.2,0.7,1],"stroke_width":3,"leading":52,"baseline_shift":2,"horizontal_scale":90,"vertical_scale":100,"all_caps":true}
```

Supply only the fields you want to change. Use JSON booleans for switches and lowercase enum values with underscores.

- Set `font` to a PostScript name. Use pixels for `font_size` (0.1–1296) and `leading` (nonnegative), or set `auto_leading`. Use thousandths of an em for `tracking` (−10000 to 10000), `kerning` and `first_kerning`. `auto_kern` accepts `metrics`, `optical` and `none`.
- Use pixels for `baseline_shift`. Set `baseline_option` to `normal`, `superscript` or `subscript`. You can also specify `baseline_direction`. Use percentages for `horizontal_scale` and `vertical_scale` (1–10000) and `tsume` (0–100).
- Supply four RGBA components between 0 and 1 for `fill_color` and `stroke_color`. Use nonnegative pixels for `stroke_width`. Other fields are `fill`, `stroke`, `stroke_over_fill`, `swap_fill_and_stroke`, `fill_and_stroke` and `line_join`.
- Character switches include `faux_bold`, `faux_italic`, `all_caps`, `small_caps`, `ligatures`, `hindi_digits` and `no_break`.
- Paragraph `justification` accepts `left`, `center`, `right`, `justify_last_left`, `justify_last_center`, `justify_last_right` and `justify_all`. Use pixels for `left_indent`, `right_indent`, `first_line_indent`, `space_before` and `space_after`. Other switches include `hanging_punctuation`, `top_leading`, `every_line` and `right_to_left`.
- Box text supports `box_align` and `first_baseline`, plus `box_inset` and `first_baseline_min` in nonnegative pixels. Use `reset_character` or `reset_paragraph` to reset settings before applying the new values.

## Agent skills

Each skill declares an exported function and a JSON Schema in `[[command]]`. In the first example, change the plugin ID to `org.example.tools` and replace `[[data]]` and its fields with the following tables.

```toml
[permissions]
project = "read"

[script]
entry = "main.js"

[[command]]
id = "count"
name = "Count"
implementation = "script"
entry = "count"
schema = "input.json"
agent = "read"
```

Put `export function count() { return { items: app.project.numItems }; }` in `main.js`. For a Chinese name, put `name = "统计条目数"` under `[command.count]` in `locales/zh-CN.toml`.

The counting function takes no arguments. Save this as `input.json`.

```json
{"type":"object","properties":{},"additionalProperties":false}
```

The schema describes a JSON object and can be up to 256 KiB. Define every `required` field in `properties`. Functions return a JSON value. The BAE command is `plugin.org.example.tools.count` and the MCP tool is `plugin_org_example_tools_count`. The full command ID including its prefix must fit in 64 bytes. Avoid underscores in skill IDs.

- `agent = "read"` reads the live project, including previews, without copying it. The skill cannot write, even in a package that also declares a write skill.
- `agent = "write"` requires both `project = "write"` under `[permissions]` and write permission for the caller. A successful edit is one undo step. Denied or failed edits leave the project unchanged.
- Both modes allow 10 seconds per call and up to 64 MiB of script heap. The generated `agent-skill` package demonstrates both modes.

Format extensions and connections to external programs are reserved for a future release.
