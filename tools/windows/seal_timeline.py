"""Window probes from the BAE interface group (#3374, #3379 and #3385)."""
from collections import Counter
import re
import time

from PIL import Image

from seal_ui import MAC, check, mid, wait


def clear(walk):
    walk.scene('l.name="Card"; var s=l.property("ADBE Layer Styles");'
               's.property("dropShadow/enabled").enabled=true;s.property("outerGlow/enabled").enabled=true;')
    read = ('var c=app.project.activeItem;var s=c.numLayers && c.layer(1).property("ADBE Layer Styles");'
            '[c.numLayers,s && s.property("dropShadow/enabled").enabled,'
            's && s.property("outerGlow/enabled").enabled].join("|");')
    glow = "· (Outer Glow|外发光) · (Select|选择)$"
    shadow = "· (Drop Shadow|投影) · (Select|选择)$"

    def reveal():
        if not walk.find("· (Layer Styles|图层样式)$"):
            walk.tap("Card.*· (Expand|展开)$")
        if not walk.find(glow):
            walk.tap("· (Layer Styles|图层样式)$")
        walk.box(glow)
        walk.box(shadow)

    def verify(expected, action):
        actual = walk.js(read)
        check(actual == expected, f"{action}: layers|shadow|glow expected {expected}, saw {actual}")

    reveal()
    walk.before()
    for key in ("Delete", "Backspace", "Clear"):
        walk.tap(glow)
        walk.shot(key + "-before")
        if key == "Clear":
            walk.menu(*(("编辑", "清除") if walk.zh else ("Edit", "Clear")))
        else:
            walk.key(key)
        wait(lambda: not walk.find(glow), f"remove outer glow with {key}")
        walk.box(shadow)
        verify("1|true|false", key)
        walk.shot(key + "-after")
        walk.key("Ctrl+Z")
        verify("1|true|true", key + " undo")
        reveal()
        walk.shot(key + "-undo")
    for item, chinese in (("Transform", "变换"), ("Blending Options", "混合选项")):
        walk.tap(f"· ({item}|{chinese}) · (Select|选择)$")
        walk.key("Delete")
        verify("1|true|true", item)
        walk.shot("protected-" + item.replace(" ", "-"))
    return "Delete, Backspace, Edit > Clear: 1|true|false → undo 1|true|true. Protected groups kept."


def contrast(a, b):
    def luminance(rgb):
        def linear(value):
            v = value / 255
            return v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4
        return sum(weight * linear(value) for weight, value in zip((.2126, .7152, .0722), rgb))
    lo, hi = sorted((luminance(a), luminance(b)))
    return (hi + .05) / (lo + .05)


def markers(walk, theme):
    walk.open(theme=theme)
    walk.js('var c=app.project.items.addComp("Marker visibility",640,360,1,6,25);'
            'function row(name){var l=c.layers.addSolid([.3,.6,.9],name,100,100,1);'
            'var m=new MarkerValue("@car   Marker duration");m.duration=2;l.marker.setValueAtTime(1,m);'
            'var s=new MarkerValue("Stop   Marker");s.duration=.08;l.marker.setValueAtTime(4,s);}'
            'row("Unselected");row("Selected");c.openInViewer();1;')
    walk.box("@car")
    walk.before()
    ratios = []
    width = walk.screen_width()
    for label in range(1, 17):
        actual = walk.js('var c=app.project.activeItem;'
                         f'c.layer(1).label=c.layer(2).label={label};'
                         'c.layer(2).selected=false;c.layer(1).selected=true;'
                         '[c.layer(1).label,c.layer(2).label,c.layer(1).selected,c.layer(2).selected].join(",");')
        check(actual == f"{label},{label},true,false", f"label {label}, got {actual}")
        time.sleep(1.5)
        bounds = walk.find(r"Marker · @car.* · [0-9]")
        if len(bounds) != 2:
            bounds = walk.find(r"@car(?!.*Duration)")
        check(len(bounds) == 2, f"{label}: marker rectangles {bounds}")
        name = f"label-{label:02}"
        walk.shot(name)
        image = Image.open(walk.out / (name + ".png")).convert("RGB")
        pixels = image.width / width
        scale = pixels if MAC else walk.app.scale()
        for row, (_, top, right, bottom) in enumerate(bounds):
            x, y = right * pixels, (top + bottom) * pixels / 2
            region = image.crop((round(x + 4*scale), round(y - 4*scale), round(x + 69*scale), round(y + 4*scale)))
            colors = Counter(region.getdata())
            background = colors.most_common(1)[0][0]
            ratio = max(contrast(color, background) for color, count in colors.items() if count >= 2)
            print(theme, "label", label, "row", row, "contrast", ratio, flush=True)
            ratios.append((ratio, label, row))
    low = min(ratios)
    check(len(ratios) == 32 and low[0] >= 4.5, f"{theme} below 4.5: {[r for r in ratios if r[0] < 4.5]}")
    return f"{theme}: 32/32, minimum {low[0]:.3f} at label {low[1]} row {low[2]}"


MODES = ("Normal|Dissolve|Dancing Dissolve|Darken|Multiply|Color Burn|Classic Color Burn|Linear Burn|Darker Color|"
         "Add|Lighten|Screen|Color Dodge|Classic Color Dodge|Linear Dodge|Lighter Color|Overlay|Soft Light|Hard Light|"
         "Linear Light|Vivid Light|Pin Light|Hard Mix|Difference|Classic Difference|Exclusion|Subtract|Divide|Hue|"
         "Saturation|Color|Luminosity|Stencil Alpha|Stencil Luma|Silhouette Alpha|Silhouette Luma|Alpha Add|"
         "Luminescent Premul").split("|")


ZH_MODES = ("正常|溶解|动态抖动溶解|变暗|相乘|颜色加深|经典颜色加深|线性加深|较深的颜色|相加|变亮|屏幕|"
            "颜色减淡|经典颜色减淡|线性减淡|较浅的颜色|叠加|柔光|强光|线性光|亮光|点光|纯色混合|差值|"
            "经典差值|排除|相减|相除|色相|饱和度|颜色|发光度|模板 Alpha|模板亮度|轮廓 Alpha|轮廓亮度|"
            "Alpha 添加|冷光预乘").split("|")


def blend(walk, height):
    from bae_window import U
    check(U.GetSystemMetrics(1) == height, f"display expected {height}, got {U.GetSystemMetrics(1)}")
    walk.scene('l.name="Card";l.selected=true;')
    names = ZH_MODES if walk.zh else MODES
    cell = "Card.* · (Mode|模式)$"
    if not walk.find(cell):
        walk.key("F4")
    walk.box(cell)
    walk.before()

    def positions(origin, nodes):
        items = {}
        for name, left, top, right, bottom in nodes:
            key = re.sub(r"\([A-Za-z]\)$", "", name.split("\t")[0])
            if key in names and right > left and bottom > top:
                items[key] = left, top, right, bottom
        print(origin, height, items, flush=True)
        missing = [key for key in names if key not in items]
        check(not missing, f"{origin} missing {missing}")
        rows = [items[key] for key in names]
        check(all(0 <= r[1] < r[3] <= height for r in rows), f"{origin} clipped {rows}")
        cuts = [i+1 for i, (a, b) in enumerate(zip(rows, rows[1:])) if b[1] < a[1]-3]
        check((not cuts if height == 1080 else len(cuts) == 1 and cuts[0] in (3, 9, 16, 23, 28, 32, 36)),
              f"{origin} at {height} split after {cuts}")
        return cuts, rows[-1]

    walk.tap(cell)
    walk.box("^" + names[-1] + "$")
    walk.shot("timeline")
    timeline, last = positions("timeline", walk.rows())
    walk.click(mid(last))
    value = walk.js('var mode=app.project.activeItem.layer(1).blendingMode;'
                    'mode===BlendingMode.LUMINESCENT_PREMUL ? "LUMINESCENT_PREMUL" : String(mode);')
    check(value == "LUMINESCENT_PREMUL", value)
    walk.shot("last-mode")
    walk.menu(*(("图层", "混合模式") if walk.zh else ("Layer", "Blending Mode")))
    walk.shot("native")
    native, _ = positions("native", [entry for h in walk.d.menus() for entry in walk.d.inside(h)])
    walk.key("Esc")
    walk.key("Esc")
    return f"{height}px, 38 modes, timeline {timeline}, native {native}, {value}"
