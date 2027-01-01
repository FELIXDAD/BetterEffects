"""Write a separate, installable API 1.2 example for each file type and the two MCP grants."""

from io import BytesIO
import json
from pathlib import Path
import sys
import zipfile


def archive(name, contents):
    buffer = BytesIO()
    with zipfile.ZipFile(buffer, "w") as out:
        out.writestr(zipfile.ZipInfo(name), contents)
    return buffer.getvalue()


def graphics():
    # The importer accepts BAE's own interchange document as the collected project.
    project = {
        "format": "bae-interchange", "format_version": "0.2.0", "profile": "ae",
        "generator": {"name": "Example", "version": "1"},
        "time": {"unit": "flicks", "flicks_per_second": 705600000, "key_time_base": "comp"},
        "prims": [{"name": "comps", "prim_type": "Folder", "children": [
            {"name": "Title", "prim_type": "Comp"}
        ]}],
    }
    return archive("project.aegraphic", archive("Title.aep", json.dumps(project)))


def header(kind):
    return f'''schema_version = 1

[plugin]
id = "org.example.data-{kind}"
version = "1.0.0"
name = "Studio {kind}"
api = "1.2"
host = ">=0.2.18"
license = "Apache-2.0"
'''


def examples(root):
    def item(kind, en, zh, data, ext="json", extra=""):
        dest = root / kind
        (dest / "locales").mkdir(parents=True)
        config = header(kind) + f'''
[[data]]
id = "studio"
name = "{en}"
kind = "{kind}"
file = "studio.{ext}"
{extra}'''
        (dest / "bae-plugin.toml").write_text(config, encoding="utf-8")
        (dest / "locales/zh-CN.toml").write_text(f'[data.studio]\nname = "{zh}"\n', encoding="utf-8")
        if isinstance(data, (dict, list)):
            data = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
        (dest / ("studio." + ext)).write_bytes(data if isinstance(data, bytes) else data.encode())

    def frame(index, tabs):
        return {"frame": {"id": index, "tabs": tabs, "active": 0}}

    item("workspace", "Two rows", "上下两栏", {"root": {"split": {
        "axis": "Column", "sizes": [2, 1],
        "children": [frame(1, ["composition", "project"]), frame(2, ["timeline"])],
    }}})
    item("keymap", "Save with F6", "F6 保存", {
        "kind": "bae-keyboard-shortcuts", "version": 1, "keymap": "ae",
        "add": [{"chord": "F6", "action": "file.save"}],
    }, "txt")
    item("composition-preset", "Square 25", "方形 25", {
        "width": 1080, "height": 1080, "fps": 25, "pixel_aspect": 1,
    })
    item("output-preset", "PNG with alpha", "透明 PNG", {
        "format": "png", "alpha": True, "mbps": 12,
    })
    item("brush", "Soft marker", "柔边记号笔", {
        "diameter": 36, "angle": 30, "roundness": 70, "hardness": 65, "spacing": 20,
        "dynamics": [0] * 5, "minimum_size": 0,
    })
    item("lut", "Cool shadows", "冷调暗部", "LUT_1D_SIZE 3\n0 0 0.08\n0.48 0.5 0.55\n1 1 1\n", "cube")
    item("essential-graphics", "Starter title", "标题练习", graphics(), "mogrt")
    item("language", "Italiano", "意大利语", {
        "File": "File", "Window": "Finestra", "Project": "Progetto",
        "Composition": "Composizione", "Cancel": "Annulla", "Page {n}": "Pagina {n}",
    }, extra='category = "it"\n')
    item("plugin-names", "Studio controls", "示例参数", {
        "kind": "bae-personal-effect-labels", "schemaVersion": 1, "locale": "zh-CN",
        "entries": [{"matchName": "CC Light Sweep", "id": 4, "source": "Width", "kind": 10,
                     "value": "扫光宽度", "note": "调节光带的宽窄。"}],
    })
    item("easing", "Gentle stop", "轻停", [
        {"speed": 0, "influence": 66}, {"speed": 0, "influence": 25},
    ])
    item("expression", "Half speed", "半速", "valueAtTime(time * 0.5)\n", "txt")
    item("text-style", "Headline", "标题", {
        "font_size": 72, "tracking": 30, "faux_bold": True, "fill_color": [0.96, 0.8, 0.6, 1],
        "leading": 84, "stroke_color": [0.1, 0.2, 0.3, 1], "stroke_width": 2.5,
        "baseline_shift": 2, "baseline_option": "normal", "all_caps": True,
        "horizontal_scale": 102, "vertical_scale": 100,
    })
    item("palette", "Tide", "潮汐", {
        "stops": [[0, 0.04, 0.12, 0.24], [0.4, 0.09, 0.51, 0.56], [1, 0.97, 0.89, 0.73]],
    })
    dest = root / "agent-skill"
    (dest / "locales").mkdir(parents=True)
    (dest / "locales/zh-CN.toml").write_text('''[command.count]
name = "统计条目数"

[command.square]
name = "新建方形合成"
''', encoding="utf-8")
    manifest = header("agent-skill") + '''
[permissions]
project = "write"

[script]
entry = "main.js"
'''
    for name, mode in [("count", "read"), ("square", "write")]:
        manifest += f'''
[[command]]
id = "{name}"
name = "{name.title()}"
implementation = "script"
entry = "{name}"
schema = "input.json"
agent = "{mode}"
'''
    (dest / "bae-plugin.toml").write_text(manifest, encoding="utf-8")
    (dest / "input.json").write_text('{"type":"object","properties":{},"additionalProperties":false}\n')
    (dest / "main.js").write_text('''export function count() { return { items: app.project.numItems }; }
export function square() {
    const comp = app.project.items.addComp("Square", 1080, 1080, 1, 2, 25);
    return { name: comp.name };
}
''')


if __name__ == "__main__":
    examples(Path(sys.argv[1]))
