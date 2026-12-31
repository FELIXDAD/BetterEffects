"""Isolated Windows VM only. Drag timeline rows, accept the real Save As prompt and reload the FFX."""
import ctypes as C
from ctypes import wintypes as W
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import tempfile
import traceback

from bae_window import Bae, until, write
from presets import ask, file_name, SAMPLES
from use_mouse import EMPTY, FIND, RIGHT, TIMELINE, Mouse, press


SOLID = 'c.layers.addSolid([1,0,0],"Solid",80,60,1,4)'
TEXT = 'c.layers.addText("Hello")'
ANIMS = '.property("ADBE Text Properties").property("ADBE Text Animators")'
ANIMATOR = ANIMS + '.property(1)'
SELECTOR = '.property("ADBE Text Selectors").property(1).property("ADBE Text Percent Start")'
TYPE = ('var a=s'+ANIMS+'.addProperty("ADBE Text Animator");'
        'a.property("ADBE Text Selectors").addProperty("ADBE Text Selector");'
        'a'+SELECTOR+'.setValue(23);'
        'a.property("ADBE Text Animator Properties").addProperty("ADBE Text Opacity").setValue(14);')
MASK = ('var m=s.property("Masks").addProperty("ADBE Mask Atom"); var shape=new Shape();'
        'shape.vertices=[[15,15],[65,15],[65,45],[15,45]]; shape.closed=true;'
        'm.property("ADBE Mask Shape").setValue(shape);')
STYLE = '.property("ADBE Layer Styles").property("dropShadow/enabled").enabled'
VECTORS = '.property("ADBE Root Vectors Group")'
SHAPE = ('var g=s'+VECTORS+'.addProperty("ADBE Vector Group");'
         'g.property("ADBE Vectors Group").addProperty("ADBE Vector Shape - Rect").property("ADBE Vector Rect Size").setValue([120,50]);')
ROTATE = 't.property("Rotation").setValue(31);'
BOTH = ROTATE+'t.property("Opacity").setValue(52);'
BOTH_READ = 't.property("Rotation").value+"/"+t.property("Opacity").value'
KEYS = 'p.setValueAtTime(0,[100,80]);p.setValueAtTime(1,[200,80]);p.setValueAtTime(2,[300,80]);'
TIMES = 'p.numKeys+"/"+p.keyTime(1).toFixed(2)+"/"+p.keyTime(p.numKeys).toFixed(2)+"/"+p.keyValue(p.numKeys)[0]'
CASES = [
    ("Effect", SOLID, 's.property("Effects").addProperty("ADBE Fill");', "E", "Fill", 'l.property("Effects").property(1).matchName', "ADBE Fill"),
    ("Animator", TEXT, TYPE, "UU", "Animator 1", 'l'+ANIMATOR+SELECTOR+'.value+"/"+l'+ANIMATOR+'.property("ADBE Text Animator Properties").property("ADBE Text Opacity").value', "23/14"),
    ("Selector", TEXT, TYPE, "UU", "Range Selector 1", 'l'+ANIMATOR+SELECTOR+'.value', "23"),
    ("Mask", SOLID, MASK, "M", "Mask 1", 'l.property("Masks").property(1).property("ADBE Mask Shape").value.vertices.length', "4"),
    ("Transform", SOLID, BOTH, "UU", "Transform", BOTH_READ, "31/52"),
    ("Single", SOLID, BOTH, "R", "Rotation", BOTH_READ, "31/100"),
    ("Keys", SOLID, KEYS, "U", "Position", TIMES, "2/0.60/2.60/300"),
    ("Style", SOLID, 's'+STYLE+'=true;', "UU", "Drop Shadow", 'l'+STYLE, "true"),
    ("Shape", "c.layers.addShape()", SHAPE, "UU", "Group 1",
        'l'+VECTORS+'.property(1).property("ADBE Vectors Group").property(1).property("ADBE Vector Rect Size").value.join("/")', "120/50"),
    ("Multi", SOLID, BOTH, "UU", "Opacity", BOTH_READ, "31/52"),
]


def cursor():
    class Info(C.Structure):
        _fields_ = [("size", W.DWORD), ("flags", W.DWORD), ("handle", W.HANDLE), ("point", W.POINT)]
    info = Info()
    info.size = C.sizeof(info)
    user = C.windll.user32
    assert user.GetCursorInfo(C.byref(info))
    user.LoadCursorW.restype = W.HANDLE
    return "forbidden" if user.LoadCursorW(None, 32648) == info.handle else "other"


def center(r):
    return ((r[0]+r[2])/2, (r[1]+r[3])/2)


def text(r):
    return (min(r[0]+20, center(r)[0]), center(r)[1])


def read(d, expr, layer="Destination"):
    return str(ask(d, FIND.split("\n")[0]+'var l=c.layer("'+layer+'"),t=l.property("Transform"),p=t.property("Position");String('+expr+');'))


def show(d, key, name, label):
    d.ready('c.layer("Source").selected=true;')
    d.hand.click(d.layer("Source"))
    d.settle()
    for k in key:
        press(k)
    d.settle()
    pat = "“Source” · "
    wanted = pat + re.escape(name) + (r" · Keyframe" if label == "Keys" else (r"$" if label in ("Single", "Multi") else " · Select$"))
    print("looking for", wanted, flush=True)
    for group in ("Text", "Animator 1", "Layer Styles", "Contents", "Effects", "Transform"):
        rows = d.rects(wanted, TIMELINE)
        if rows:
            break
        if d.rects(pat+group+"$", TIMELINE):
            d.hand.click(d.middle(pat+group+"$", TIMELINE))
            d.settle()
    print("rows", [n[0] for n in d.panels.read() if "“Source” · " in n[0]][:75], flush=True)
    rows = d.rects(wanted, TIMELINE)
    assert rows, wanted
    if label == "Keys":
        assert len(rows) == 3, rows
        d.hand.click(center(rows[0]))
        d.settle()
        d.hand.click(center(rows[-1]), keys=("Shift",))
        d.settle()
        return center(rows[0])
    if label == "Multi":
        d.hand.click(text(d.rect(pat+"Rotation$", TIMELINE)))
        d.settle()
        d.hand.click(text(rows[0]), keys=("Ctrl",))
        d.settle()
    else:
        d.hand.click(text(rows[0]))
        d.settle()
    return text(rows[0])


def drag(d, own, result, case):
    label, make, setup, key, name, expr, wanted = case
    bae = d.bae
    code = (EMPTY+'var c=app.project.items.addComp("MOUSE",400,300,1,4,25);'
            'function add(){return '+make+';}var dst=add(),s=add();dst.name="Destination";s.name="Source";'
            'var t=s.property("Transform"),p=t.property("Position");'+setup+'c.openInViewer();c.time=.6;"made";')
    stage = ask(d, code)
    assert stage == "made", stage
    d.settle()
    d.find_effect("")
    press("Backspace")
    d.settle()
    start = show(d, key, name, label)
    # Selecting the layer enlarges Properties above this panel.
    header = d.rect("^Effects & Presets$", RIGHT)
    target = d.middle("^Blur & Sharpen$", RIGHT)
    print("header", header, "start", start, "target", target, flush=True)
    assert target[1] > header[3] + 35
    result["selected"] = str(ask(d, FIND.split("\n")[0]+'c.layer("Source").property("Transform").property("Position").selectedKeys.join(",");'))
    bae.shot(label+" before")
    release = d.hand.release

    def observe(button):
        try:
            result["listCursor"] = cursor()
            bae.shot(label+" drag")
            if label == "Single":
                d.hand.go((header[0]+70, header[3]+14))
                time.sleep(.8)
                result["searchCursor"] = cursor()
                bae.shot(label+" forbidden")
                d.hand.go(target)
                time.sleep(.8)
        finally:
            release(button)

    d.hand.release = observe
    try:
        d.hand.drag(start, target, hold=.8)
    finally:
        d.hand.release = release
    dialog = until(bae.dialog, 20, None)
    bae.shot(label+" released")
    assert dialog, "no Save As dialog"
    offered = result["offered"] = file_name(dialog)
    bae.shot(label+" save preset")
    result["name"] = offered.removesuffix(".ffx") == "Untitled"
    saved = "Untitled"
    press("Enter")
    file = own/(saved+".ffx")
    result["saved"] = bool(until(file.is_file, 20, None))
    assert result["saved"], "not saved to default folder"
    shutil.copy(file, Path(bae.out)/("Check"+label+".ffx"))
    assert file.read_bytes()[:4] == b"RIFX", "wrong file format"
    pat = "^"+saved+"$"
    result["visible"] = bool(until(lambda: d.rects(pat, RIGHT), 9, None))
    bae.shot(label+" saved")
    if not result["visible"]:
        d.find_effect(saved)
    if label == "Keys":
        result["original"] = read(d, TIMES, "Source")
    d.ready('c.layer("Destination").selected=true;')
    d.hand.click(d.middle(pat, RIGHT), times=2)
    d.settle()
    result["read"] = read(d, expr)
    result["expected"] = wanted
    bae.shot(label+" applied")
    assert result["read"] == wanted, "values after double click"
    assert result.get("original", "3/0.00/2.00/300") == "3/0.00/2.00/300", "source keys moved"
    assert result["listCursor"] != "forbidden" and result.get("searchCursor", "forbidden") == "forbidden", "cursor"
    assert result["visible"] and result["name"], "new entry hidden or default name wrong"


def shortcut(file, to):
    cmd = '$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:LNK); $s.TargetPath=$env:DST; $s.Save()'
    temp = Path.cwd()/"work"/file.name
    subprocess.run(["powershell", "-NoProfile", "-Command", cmd], check=True,
                   env={**os.environ, "LNK":str(temp), "DST":str(to)})
    shutil.move(temp, file)


def preset(file):
    file.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy(Path(SAMPLES)/"transform.ffx", file)
    return file


def folders(own, root):
    adobe = own.parents[1]
    preset(adobe/"After Effects (Beta)"/"User Presets"/"TestBeta.ffx")
    preset(adobe/"After Effects 2023"/"用户预设"/"TestOther.ffx")
    preset(adobe/"After Effects 2023"/"用户预设"/"TestTwin.ffx")
    preset(adobe/"After Effects 2025"/"任意名称"/"Nested"/"TestLocale.ffx")
    preset(own/"TestTwin.ffx")
    preset(own/"TestChanged.ffx")
    shutil.copy(Path(SAMPLES)/"effects.ffx", adobe/"After Effects 2023"/"用户预设"/"TestChanged.ffx")
    lib = Path(tempfile.mkdtemp(dir=os.environ["LOCALAPPDATA"]))
    print("Shortcut drive", lib.drive, "library under", own.drive, flush=True)
    shortcut(own/"to folder.lnk",preset(lib/"Folder"/"TestLink.ffx").parent)
    shortcut(own/"TestSingle.lnk",preset(lib/"TestSingle.ffx"))
    target = preset(lib/"Junction"/"TestJunction.ffx").parent
    subprocess.run(["cmd","/c","mklink","/J",str(own/"junction"),str(target)],check=True)
    preset(own/"Studio 01 - AE 2026.ffx")
    preset(adobe/"After Effects 2023"/"用户预设"/"Studio 02 - AE 2023.ffx")
    preset(adobe/"After Effects (Beta)"/"User Presets"/"Studio 03 - Beta.ffx")
    preset(lib/"Folder"/"Studio 04 - Shortcut.ffx")
    preset(target/"Studio 05 - Junction.ffx")


def check_folder(d, name, result):
    d.find_effect(name)
    if name == "TestChanged":
        result["versions"] = [y for y in (2023, 2026) if d.rects(r"^TestChanged \(After Effects "+str(y)+r"\)$", RIGHT)]
        assert result["versions"] == [2023, 2026], "missing version"
        bae = d.bae
        bae.shot(name)
        return
    found = d.rects("^"+name+"$", RIGHT)
    result["count"] = len(found)
    assert len(found) == (2 if name == "TestInstall" else 1), name


def empty(d, library, result):
    d.find_effect("")
    d.hand.click(d.middle(r"^\* Animation Presets$",RIGHT))
    d.settle()
    if not d.rects("^User Presets$",RIGHT):
        header = d.rect("^Effects & Presets$", RIGHT)
        d.hand.go((header[0]+80, header[3]+110))
        for _ in range(5):
            d.hand.event(0x0800,-120)
            d.settle()
            if d.rects("^User Presets$",RIGHT):
                break
    d.hand.click(d.middle("^User Presets$", RIGHT))
    d.settle()
    d.bae.shot("empty")
    link = d.middle("^Add Preset Folder", RIGHT)
    d.hand.click(link)
    assert until(d.bae.dialog,7,None), "no folder picker"
    d.bae.shot("picker")
    press("Ctrl+L")
    write(str(library))
    press("Enter")
    time.sleep(1.2)
    press("Enter")
    time.sleep(2)
    d.bae.shot("chosen")
    if d.bae.dialog():
        press("Alt+S")
        time.sleep(2)
    assert not d.bae.dialog(), "picker did not close"
    result["remembered"] = [p.read_text(encoding="utf-8") for p in Path(d.bae.home).rglob("folders.json")]
    check_folder(d, "TestManual", result)
    assert result["remembered"], "folder setting absent"


def main():
    exe, out = map(Path, sys.argv[1:3])
    exe, out = exe.resolve(), out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    root = out.parent.parent/"work"/out.name
    own = root/"测试用户"/"文档"/"Adobe"/"After Effects 2026"/"User Presets"
    own.mkdir(parents=True)
    os.environ["OneDrive"] = str(root/"测试用户")
    project = root/"sample.aep"
    project.write_bytes(gzip.open(Path(SAMPLES).resolve().parent/"aep"/"eyes.aep.gz").read())
    library = preset(root/"Other"/"TestManual.ffx").parent
    if "scan" in sys.argv:
        folders(own, root)
    bae = Bae(str(exe), str(out), {"previews.cache_frames_when_idle":False})
    records = {}

    def record(label, perform):
        result = records[label] = {}
        try:
            perform(result)
            result["ok"] = True
        except Exception as e:
            result["error"] = repr(e)
            traceback.print_exc()
            bae.shot(label+" error")
            press("Esc")
            d.settle()
        finally:
            print("RESULT", label, result, flush=True)
            (out/"report.json").write_text(json.dumps(records, ensure_ascii=False, indent=2),encoding="utf-8")

    try:
        assert until(bae.endpoint,60,"endpoint")
        bae.prepared()
        bae.front()
        d = Mouse(bae,str(root/"picture.png"))
        print(d.open(str(project)), flush=True)
        bae.front()
        if "scan" not in sys.argv:
            for case in CASES:
                if case[0] not in sys.argv:
                    continue
                record(case[0], lambda r: drag(d, own, r, case))
        if "folders" in sys.argv:
            record("AddFolder", lambda r: empty(d, library, r))
        if "scan" not in sys.argv:
            return
        def five_sources(result):
            d.find_effect("Studio")
            result["items"] = [n[0] for n in d.panels.read() if re.match("^Studio 0[1-5] - ",n[0])]
            d.hand.go((430, 225))
            d.settle()
            bae.shot("Studio five sources")
            assert len(set(result["items"])) == 5, result
        record("Five sources", five_sources)
        d.find_effect("Test")
        bae.shot("new files")
        for name in "TestTwin TestChanged TestLink TestSingle".split():
            record(name, lambda r: check_folder(d, name, r))
    finally:
        bae.process.kill()
        bae.process.wait()
        if not out.name.startswith("old") and any("error" in r for r in records.values()):
            sys.exit(1)


if __name__ == "__main__":
    main()
