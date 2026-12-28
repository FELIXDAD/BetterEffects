"""A layered PSD that BAE shows is changed and saved in the real Photoshop, and BAE comes to the front at once (#2643):

    python tools/windows/photoshop_saves.py <bae.exe> <out folder> [--big <pixels wide>]

Needs Photoshop, `pip install comtypes pillow`, and a screen nobody uses for some minutes: windows come to the front. The PSD is
made here. BAE comes to the front while Photoshop still writes. After each save every layer of the comp still has to have its own picture: none is missing but the one that was deleted,
and where the look changed, BAE's picture is Photoshop's (which writes it as a PNG beside it). The pictures of the window are in
<out folder>. Documents that are open in Photoshop are left alone.
"""
import base64, io, json, os, shutil, subprocess, sys, time

import comtypes.client

from bae_window import HOME_NEW_PROJECT, Bae, Results, click, until

LAYERS = ["Ground", "Same", "Same", "Card", "Badge", "Last"]
MAKE = """app.preferences.rulerUnits = Units.PIXELS; app.displayDialogs = DialogModes.NO;
var d = app.documents.add(%(w)d, %(h)d, 72, "saves", NewDocumentMode.RGB, DocumentFill.TRANSPARENT);
function fill(l, x, y, w, h, r, g, b) { d.activeLayer = l; var c = new SolidColor(); c.rgb.red = r; c.rgb.green = g; c.rgb.blue = b;
  var s = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]; for (var i = 0; i < 4; i++) { s[i][0] *= d.width.value / 1200; s[i][1] *= d.height.value / 800; }
  d.selection.select(s); d.selection.fill(c); d.selection.deselect(); }
var names = %(names)s, places = [[0, 0, 1200, 800, 30, 34, 52], [60, 60, 300, 200, 220, 90, 60], [420, 60, 300, 200, 70, 160, 210], [780, 60, 300, 200, 120, 190, 90], [60, 420, 300, 260, 240, 200, 70], [420, 420, 660, 260, 160, 110, 210]];
for (var i = 0; i < names.length; i++) { var l = i ? d.artLayers.add() : d.activeLayer; l.name = names[i]; var p = places[i]; fill(l, p[0], p[1], p[2], p[3], p[4], p[5], p[6]); }
d.activeLayer = d.artLayers.getByName("Badge"); executeAction(stringIDToTypeID("newPlacedLayer"), undefined, DialogModes.NO); d.activeLayer.name = "Badge";
var o = new PhotoshopSaveOptions(); o.layers = true; d.saveAs(new File(%(psd)s), o, false, Extension.LOWERCASE); "" + d.artLayers.length;"""
BEGIN = """app.displayDialogs = DialogModes.NO; var d = null; for (var i = 0; i < app.documents.length; i++) if (app.documents[i].name.indexOf("saves") == 0) d = app.documents[i]; app.activeDocument = d;
function named(n, k) { var f = []; for (var i = 0; i < d.artLayers.length; i++) if (d.artLayers[i].name == n) f.push(d.artLayers[i]); return f[k || 0]; }
function paint(l, r, g, b) { d.activeLayer = l; var c = new SolidColor(); c.rgb.red = r; c.rgb.green = g; c.rgb.blue = b; d.selection.selectAll(); d.selection.fill(c, ColorBlendMode.NORMAL, 100, true); d.selection.deselect(); }
"""
# What is done, whether BAE's picture has to become Photoshop's, and how many layers are gone then.
STEPS = [
    ("the content of one of two layers of a name", 'paint(named("Same", 1), 250, 250, 250);', True, 0),
    ("another name", 'named("Card").name = "Card, renamed";', True, 0),
    ("a layer more, in the middle", 'var l = d.artLayers.add(); l.name = "Same"; l.move(named("Card, renamed"), ElementPlacement.PLACEAFTER);', True, 0),
    ("another order", 'named("Last").move(named("Ground"), ElementPlacement.PLACEBEFORE);', True, 0),
    ("the smart object", 'd.activeLayer = named("Badge"); executeAction(stringIDToTypeID("placedLayerEditContents"), undefined, DialogModes.NO); var e = app.activeDocument; var c = new SolidColor(); c.rgb.red = 20; c.rgb.green = 230; c.rgb.blue = 200; e.selection.selectAll(); e.selection.fill(c); e.save(); e.close(); app.activeDocument = d;', True, 0),
    ("one layer deleted", 'named("Card, renamed").remove();', False, 1),
    ("two layers merged", 'd.activeLayer = named("Last"); d.activeLayer.merge();', False, None),
]
WATCH = """var c = null; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i) instanceof CompItem) c = c || app.project.item(i);
var out = []; for (var i = 1; i <= c.numLayers; i++) { var s = c.layer(i).source; out.push([c.layer(i).name, s ? s.footageMissing : false, s ? s.name : ""]); } JSON.stringify(out);"""


def main():
    from PIL import Image, ImageChops, ImageStat

    if sys.argv[1] == "--do":
        with open(sys.argv[2], encoding="utf-8") as file:
            comtypes.client.CreateObject("Photoshop.Application", dynamic=True).DoJavaScript(file.read())
        return
    exe, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    wide = int(sys.argv[sys.argv.index("--big") + 1]) if "--big" in sys.argv else 1200
    os.makedirs(out, exist_ok=True)
    psd, results = os.path.join(out, "saves.psd"), Results()
    slash = lambda path: json.dumps(path.replace("\\", "/"))
    ps = comtypes.client.CreateObject("Photoshop.Application", dynamic=True)
    print("Photoshop", ps.Version, "layers:", ps.DoJavaScript(MAKE % {"w": wide, "h": wide * 2 // 3, "names": json.dumps(LAYERS), "psd": slash(psd)}), f"{os.path.getsize(psd) / 1e6:.1f} MB", flush=True)
    bae = Bae(exe, out, {"appearance.language": "en"})
    until(bae.endpoint, 90, "endpoint"); bae.prepared(); bae.front()
    click(*bae.at_points(HOME_NEW_PROJECT)); time.sleep(3)

    def script(source):
        answer = json.loads(bae.tool("script_run", source=source))
        return answer["output"]["result"] if answer.get("ok") else print("script:", str(answer)[:500])

    script(f"var o = new ImportOptions(new File({slash(psd)})); o.importAs = ImportAsType.COMP_CROPPED_LAYERS; app.project.importFile(o); "
           f"for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i) instanceof CompItem) app.project.item(i).openInViewer(); app.project.save(new File({slash(os.path.join(out, 'Saves.bae'))})); 'made';")
    comp = until(lambda: bae.comps(), 30, "comp")[0]

    def picture():
        answer = bae.ask("tools/call", {"name": "render_frame", "arguments": {"comp": comp, "frame": 0, "scale": 1}})
        for part in answer.get("result", {}).get("content", []):
            if part.get("type") == "image":
                return Image.open(io.BytesIO(base64.b64decode(part["data"]))).convert("RGB")

    def apart(other):
        mine = picture()
        if mine is None:
            return 999.0
        return max(ImageStat.Stat(ImageChops.difference(mine, other.resize(mine.size))).mean)

    def look(step, same, gone):
        """Until all is as it has to be, and then still so a little later."""
        png = os.path.join(out, step.replace(" ", "-").replace(",", "") + ".png")
        ps.DoJavaScript(BEGIN + f"var o = new PNGSaveOptions(); d.saveAs(new File({slash(png)}), o, true, Extension.LOWERCASE);")
        want = Image.new("RGB", Image.open(png).size); want.paste(Image.open(png).convert("RGB"))
        began, state = time.time(), None
        while time.time() < began + 90:
            layers = json.loads(script(WATCH)); missing = [name for name, gone_, _ in layers if gone_]
            off = apart(want) if same else 0.0
            state = f"missing {missing}, picture {off:.2f} of 255 from Photoshop's" if same else f"missing {missing}"
            if (gone is None or len(missing) == gone) and off < 2.0:
                time.sleep(3)
                again = [name for name, gone_, _ in json.loads(script(WATCH)) if gone_]
                bae.shot(step); results.add(again == missing, f"{step}: right after {time.time() - began - 3:.1f} s, {state}")
                return
            time.sleep(0.5)
        bae.shot(step); results.add(False, f"{step}: after 90 s {state}")

    look("as it was made", True, 0)
    for step, change, same, gone in STEPS:
        # (Somebody else tells Photoshop to: this program does not wait for the end of it.)
        began, todo = time.time(), os.path.join(out, "step.jsx")
        with open(todo, "w", encoding="utf-8") as file:
            file.write(BEGIN + change + " d.save();")
        saving = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--do", todo]); time.sleep(0.4); bae.front()
        there = time.time() - began; saving.wait(300); print(f"-- {step}: BAE was in front after {there:.1f} s, saved after {time.time() - began:.1f} s", flush=True); bae.front()
        look(step, same, gone)
    print("log:", [line.strip()[:200] for line in open(bae.log.name, encoding="utf-8", errors="replace") if "saves.psd" in line and ("WARN" in line or "ERROR" in line)][:10], flush=True)
    ps.DoJavaScript(BEGIN + "d.close(SaveOptions.DONOTSAVECHANGES);")
    if "--keep" not in sys.argv:
        shutil.rmtree(os.path.join(out, "home", "cache"), ignore_errors=True)
    results.end(bae)


main()
