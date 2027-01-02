"""Exercise installed settings and an actual Agent in Windows or macOS.

python tools/windows/plugin_settings.py path/to/bae output [--before path/to/baseline]
Use a fresh hosted CI desktop. Requires Pillow and, on Windows, comtypes.
All test data, including the source skin, live in a temporary BAE_HOME.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import traceback

from PIL import Image, ImageChops, ImageDraw, ImageGrab

from seal_ui import Desktop, MAC, check, mid, wait

ID = "org.example.pip"
GEAR = r"^(Plug-in Settings|插件设置) Pip$"
RESET = r"^(Restore Defaults|恢复默认)$"
SCENE = """
var c=app.project.items.addComp("Pointer",640,480,1,2,25);
var l=c.layers.addSolid([0.11,0.18,0.25],"Marker",640,480,1);
c.openInViewer();l.selected=false;l.position.setValue([320,240]);"ready";
"""


def fixture(root):
    """An original high-resolution actor with narrow vertical stripes."""
    base = root / "pip"
    (base / "actors").mkdir(parents=True)
    (base / "bae-plugin.toml").write_text(f"""
schema_version = 1
[plugin]
id = "{ID}"
name = "Pip"
version = "1.0.0"
api = "1.1"
host = ">=0.2.18"
[[skin]]
id = "pip"
name = "Pip"
file = "pip.toml"
""")
    (base / "pip.toml").write_text("""
skin_version = 2
[[actor]]
who = "agent:*"
color = "#fb7953"
size = 48
idle = {file="actors/pip.png"}
""")
    pic = Image.new("RGBA", (384, 384))
    p = ImageDraw.Draw(pic)
    dark, mint, peach = "#102031", "#64e8ca", "#fb7953"
    p.line((192, 34, 192, 100), fill=dark, width=20)
    p.ellipse((164, 6, 220, 62), fill=peach, outline=dark, width=10)
    for x in (94, 210):
        p.rounded_rectangle((x, 284, x + 80, 368), 26, mint, dark, 12)
    p.rounded_rectangle((18, 176, 366, 294), 52, peach, dark, 12)
    p.rounded_rectangle((46, 74, 338, 334), 84, mint, dark, 12)
    p.rounded_rectangle((72, 112, 312, 246), 60, dark)
    for x in (129, 255):
        p.ellipse((x - 17, 143, x + 17, 201), fill="white")
    p.arc((166, 173, 218, 210), 0, 180, "white", 9)
    for x in range(128, 256, 8):
        p.rectangle((x, 266, x + 3, 300), dark)
    pic.save(base / "actors/pip.png")
    return base


def setup(desk, package, scale, width):
    """The viewer absorbs resize, so the adjacent dock keeps its width in points."""
    env = {**os.environ, "BAE_HOME": str(desk.home)}
    installed = subprocess.run([desk.exe, "plugin", "install", package, "--json"], env=env,
                               capture_output=True, timeout=60)
    check(installed.returncode == 0, (installed.stdout, installed.stderr))
    values = {"appearance.language": "zh-CN" if desk.zh else "en",
              "appearance.interface_size": str(scale), "appearance.motion_skin": f"market:{ID}/pip",
              "updates.check_automatically": False, "updates.install_automatically": False,
              "startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False,
              "appearance.show_coachmarks": False}
    (desk.home / "config/preferences.json").write_text(json.dumps({
        "kind": "bae-preferences", "version": 1, "data": values}))
    frames = [{"frame": {"id": i, "tabs": [panel], "active": 0}}
              for i, panel in enumerate(("composition", "plugin_market"), 1)]
    layout = {"root": {"split": {"axis": "Row", "children": frames, "sizes": [780, width]}}}
    state = {"active": "motion", "current": {"motion": layout},
             "panels": {"plugin_market": {"installed": True}}}
    (desk.home / "state").mkdir(exist_ok=True)
    (desk.home / "state/workspaces.json").write_text(json.dumps({
        "kind": "bae-workspaces", "version": 1, "data": state}))


def capture(desk, dest):
    if MAC:
        from seal_ui import apple
        apple.ours()
        subprocess.run(["screencapture", "-x", dest], check=True, timeout=15)
    else:
        ImageGrab.grab().save(dest)
    return Image.open(dest).convert("RGB")


def actor(image, edge):
    # Isolate the viewer from the settings preview using the cyan shell.
    view = image.crop((0, 0, edge, image.height))
    red, green, blue = view.split()
    mask = ImageChops.multiply(green.point(lambda x: 255 if x > 222 else 0),
                               red.point(lambda x: 255 if 86 <= x <= 116 else 0))
    mask = ImageChops.multiply(mask, blue.point(lambda x: 255 if 188 < x < 216 else 0))
    return mask.getbbox()


def exercise(desk, out, scale, width, before, baseline):
    overrides = desk.home / "config/plugin-settings" / (ID + ".json")

    def saved():
        return json.loads(overrides.read_text()) if overrides.exists() else {}

    def wait_for_display(percent):
        desk.box(f"^{percent}%$")
        if not MAC:
            # UI Automation and the file can be several frames ahead of the
            # software adapter. Drain queued input and wait for presentation
            # before moving the Agent, while the entire viewer is still.
            desk.d.settle()
            time.sleep(2)

    def live_shot(name):
        # Use separate edits. Restoring the original position within one
        # transaction may not produce a change after the pointer has faded.
        x = 56 if edge < 350 else 320
        for position in (x - 1, x):
            desk.js(f'app.project.activeItem.layer(1).position.setValue([{position},240]);1;')
        time.sleep(1.05)

        def presented():
            image = shot(name)
            box = actor(image, edge)
            return (box, image) if box else None

        return wait(presented, "live Agent in viewer", 8)

    def shot(name):
        return capture(desk, out / f"{name}.png")

    def open_editor():
        desk.tap("^(Search|搜索)$", -1)
        desk.key("Ctrl+A")
        if MAC:
            from seal_ui import apple
            apple.ours()
            apple.osa(apple.EVENTS + "key(35,0);key(34,0);key(35,0);")
        else:
            for ch in "PIP":
                desk.key(ch)
        time.sleep(0.7)
        desk.tap(GEAR)
        sliders = wait(lambda: desk.find(r"^(Size|大小)$"), "settings page")
        slider = max(sliders, key=lambda a: a[2] - a[0])
        check(abs(slider[2] - slider[0] - 144 * scale / 100) < 14, ("scale", scale, sliders))
        return slider

    try:
        desk.open()
        desk.js(SCENE)
        time.sleep(1.5)
        image = shot("installed")
        edge = int(image.width - width * scale / 100) - 6
        if before:
            return live_shot("agent-100")
        slider = open_editor()
        print("Size slider", slider, "screen", image.size, flush=True)
        l, t, r, b = slider
        y = (t + b) // 2
        sizes = {}
        for percent in (100, 50, 200):
            if percent != 100:
                desk.drag(mid(slider), (l + 1 if percent == 50 else r - 1, y))
                wait(lambda: saved().get(":size") == percent, f"saved {percent}%")
                wait_for_display(percent)
            box, image = live_shot(f"agent-{percent}")
            sizes[percent] = box[2] - box[0]
            print("Visible actor", percent, box, flush=True)
            if baseline and percent == 100:
                original, pixels = baseline
                margin = 30
                x, y0, x1, y1 = original
                area = (max(0, x - margin), y0 - margin, min(x1 + 95, edge), y1 + 15)
                diff = ImageChops.difference(pixels.crop(area), image.crop(area))
                print("100% pixel difference", diff.getbbox(), flush=True)
                check(box == original and diff.getbbox() is None, "100% actor differs from baseline")
        for size in (50, 200):
            check(abs(sizes[size] - sizes[100] * size / 100) <= 3, sizes)
        desk.tap(r"^(Back|返回)$")
        desk.box(GEAR)
        desk.stop(graceful=True)
        prefs = desk.home / "config/preferences.json"
        current = json.loads(prefs.read_text(encoding="utf-8"))
        desk.zh = not desk.zh
        current["data"]["appearance.language"] = "zh-CN" if desk.zh else "en"
        os.environ["BAE_LANG"] = "zh" if desk.zh else "en"
        prefs.write_text(json.dumps(current), encoding="utf-8")
        desk.open()
        desk.js(SCENE)
        slider = open_editor()
        wait_for_display(200)
        check(saved().get(":size") == 200, "200% lost after reopening")
        shot("reopened")
        toggle = wait(lambda: desk.find("^显示名字$" if desk.zh else "^Show Name$"), "localized name switch")
        # Text and switch share a label. On wide panels the switch is in
        # the slider column, on narrow panels it is below the description.
        switch = max(toggle, key=lambda a: a[1] if width == 320 else a[0])
        point = (slider[0] + round(11 * scale / 100), mid(switch)[1])
        print("Name switch", toggle, "click", point, flush=True)
        desk.click(point)
        wait(lambda: saved().get(":show-name") is False, "hidden name")
        wait_for_display(200)
        live_shot("no-name")
        from seal_dialogs import wheel
        wheel(desk, slider, True)
        desk.tap(RESET)
        wait(lambda: not saved(), "reset")
        wait_for_display(100)
        time.sleep(.5)
        shot("defaults")
    except Exception:
        if desk.app:
            print("Settings", saved(), flush=True)
            shot("failed")
        raise
    finally:
        desk.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--before", type=Path)
    args = parser.parse_args()
    check(os.environ.get("GITHUB_ACTIONS") == "true" and sys.platform in ("win32", "darwin"),
          "Run on an isolated CI desktop")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="settings-") as tmp:
        root = Path(tmp)
        if MAC:
            helper = root / "seal-ax"
            subprocess.run(["swiftc", Path(__file__).with_name("seal_mac.swift"), "-o", helper], check=True)
            subprocess.run([helper, "resolution", "normal"], check=True)
            os.environ["SEAL_AX"] = str(helper)
        else:
            from seal_014 import resolution
            resolution(1920, 1080)
        os.environ["HOME"] = str(root / "user")
        (root / "user/Documents").mkdir(parents=True)
        package = fixture(root)
        failed = []
        baseline = None
        cases = [("en", 100, 320), ("zh", 150, 320), ("zh", 100, 540), ("en", 150, 472)]
        if args.before:
            cases.insert(0, ("before", 100, 320))
        for lang, scale, width in cases:
            key = f"{lang}-{scale}-{width}"
            print("Case", key, flush=True)
            (out / key).mkdir()
            before = lang == "before"
            os.environ["SEAL_LANG"] = "en" if before else lang
            exe = args.before if before else args.exe
            desk = Desktop(exe.resolve(), root / key)
            try:
                setup(desk, package, scale, width)
                observed = exercise(desk, out / key, scale, width, before,
                                    baseline if key == "en-100-320" else None)
                if before:
                    baseline = observed
            except Exception:
                traceback.print_exc()
                failed.append(key)
            finally:
                log = desk.out / "bae.txt"
                if log.exists():
                    print(log.read_text(encoding="utf-8", errors="replace")[-1400:])
        check(not failed, failed)


if __name__ == "__main__":
    main()
