# Share footage and practice projects in an extension

[中文](market-footage.md) · BAE 0.2.18 · API 1.2

Open **Effects & Presets › Footage** and search for an installed item by name. Drag it to the Project panel to import it. Drag it to the Composition panel or Timeline to add a layer as well. A single undo reverses both actions. To start a tutorial, choose **File › New › From Template**. BAE opens an untitled copy of the practice project.

## Declare an item

Place `grid.png` next to `bae-plugin.toml`. Add one `[[data]]` table per item. An extension that only supplies these files needs no script permissions.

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

Give each item a unique `id` within the package and a `name` of 1–128 printable characters. You can also supply a `description` and a [category ID](market-kinds.md) in `category`. Resolve `file` from the extension root and keep it inside that directory. A package can contain up to 256 data entries. Both the archive and its unpacked contents must fit within 30,000,000 bytes.

For a Simplified Chinese name, add a table keyed by the item ID to `locales/zh-CN.toml`.

```toml
[data.sample]
name = "双色网格"
```

## Choose a format

The submission checker and installer use the same file readers.

| `kind` | Example file | Requirements |
|---|---|---|
| `picture` | `grid.png` | A single PNG, JPG or JPEG up to 64 million pixels. BAE checks the signature and decodes the image. |
| `video` | `stripe.mp4` | A self-contained MP4 or MOV. BAE checks the video track, dimensions, media data and external references. Use H.264 for broad compatibility and verify playback on each target system. |
| `sound-effect` | `click.wav` | WAV or MP3. BAE checks the header and reads the start of the audio. |
| `music` | `cue.wav` | WAV or MP3, with the same checks as a sound effect. |
| `model` | `triangle.glb` | GLB 2.0 with geometry and textures in the file. External resources are unsupported. |
| `graphic` | `dot.svg` | An SVG up to 2 MiB. BAE creates a composition with editable shapes. Omit elements and attributes the SVG importer would skip. |
| `tutorial` | `move.baez` | Use **Package Project** to embed all media. Remove references to other projects. The practice project can contain up to 4,096 entries totaling at most 30,000,000 bytes when unpacked. |

## Try the seven examples

Run the [example generator](../../plugins/examples/footage/make.py) from the repository root with Python 3, BAE and an ffmpeg build with libx264. Choose a new output directory. Replace `bae` with the executable path if needed.

```sh
python3 plugins/examples/footage/make.py samples bae
bae plugin check samples/picture
bae plugin pack samples/picture
```

The generator writes a complete example to `samples/<kind>/` for each row above, including the manifest, Chinese name and example file. Replace `picture` in the last two commands with any of the other six kinds to check and pack that example. Follow the [submission steps](market.en.md#3-steps) to install it.

To check that the project keeps its media, drag **Two-tone grid** into a composition twice, save a `.bae` project, uninstall the extension and reopen the project. Both layers should display the grid. The `BAE Footage` folder next to the project should contain one copy of the image.

## Share the project

BAE keeps imported media for untitled projects in its data directory. When you first save a `.bae` project, export to `.aep` or save to a different folder, BAE copies the media into `BAE Footage` next to the destination. Files with the same content and format share one copy. A failed copy leaves existing links intact. Uninstalling the extension removes its entries from the browser. Imported media and editable shapes remain in the project.

When collaborating on a shared drive, give the team access to both the `.bae` project and its sibling `BAE Footage` folder. For collaborators without that drive, use **Collect Files** or send a `.baez` package with the media embedded.
