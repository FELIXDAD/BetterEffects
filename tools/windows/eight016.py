"""Isolated Windows VM only. Drag timeline rows, accept the real Save As prompt and reload the FFX."""
import ctypes as C
from ctypes import wintypes as W
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import sys

from bae_window import Bae, until, write
from presets import ask, file_name, SAMPLES
from use_mouse import EMPTY, FIND, RIGHT, TIMELINE, Mouse, press


SOLID = 'c.layers.addSolid([1,0,0],"Solid",80,60,1,4)'
ROTATE = 't.property("Rotation").setValue(31);'
BOTH = ROTATE+'t.property("Opacity").setValue(52);'
BOTH_READ = 't.property("Rotation").value+"/"+t.property("Opacity").value'
KEYS = 'p.setValueAtTime(0,[100,80]);p.setValueAtTime(1,[200,80]);p.setValueAtTime(2,[300,80]);'
TIMES = 'p.numKeys+"/"+p.keyTime(1).toFixed(2)+"/"+p.keyTime(p.numKeys).toFixed(2)+"/"+p.keyValue(p.numKeys)[0]'
CASES = [
    ("Transform", SOLID, BOTH, "UU", "Transform", BOTH_READ, "31/52"),
    ("Keys", SOLID, KEYS, "U", "Position", TIMES, "2/0.60/2.60/300"),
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
    wanted = pat + re.escape(name) + (r" · Keyframe" if label == "Keys" else " · Select$")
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
    folded = result["folded"] = label == "Keys"
    assert d.rects("^Blur & Sharpen$", RIGHT), "panel not expanded before test"
    if folded:
        d.hand.click(text(d.rect("^Effects & Presets$", RIGHT)))
        d.settle()
    start = show(d, key, name, label)
    # Selecting the layer enlarges Properties above this panel.
    header = d.rect("^Effects & Presets$", RIGHT)
    assert bool(d.rects("^Blur & Sharpen$", RIGHT)) != folded, "wrong panel state"
    target = (header[0]+66, center(header)[1])
    print("header", header, "start", start, "target", target, flush=True)
    assert header[0] < target[0] < header[2] and header[1] < target[1] < header[3]
    result["selected"] = str(ask(d, FIND.split("\n")[0]+'c.layer("Source").property("Transform").property("Position").selectedKeys.join(",");'))
    bae.shot(label+" before")
    release = d.hand.release

    def observe(button):
        try:
            result["titleCursor"] = cursor()
            bae.shot(label+" drag")
        finally:
            release(button)

    d.hand.release = observe
    try:
        d.hand.drag(start, target, hold=.8)
    finally:
        d.hand.release = release
    if "baseline" in sys.argv:
        assert not until(bae.dialog, 4, None), "unexpected baseline save"
        assert result["titleCursor"] == "forbidden", result
        result["rejected"] = True
        return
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
    d.settle()
    if folded and not d.rects(pat, RIGHT) and not d.rects("^Blur & Sharpen$", RIGHT):
        d.hand.click(text(d.rect("^Effects & Presets$", RIGHT)))
        d.settle()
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
    assert result["titleCursor"] != "forbidden", "cursor"
    assert result["name"], "default name wrong"
    assert len(list(own.glob("*.ffx"))) == 1, "expected exactly one saved preset"
    if folded:
        assert result["selected"] == "1,3", result


def coords(d, result):
    make = """var c=app.project.items.addComp("MOUSE",320,180,1,1,25);
    var parentLayer=c.layers.addSolid([.1,.2,.3],"Parent",32,30,1);
    parentLayer.threeDLayer=true; parentLayer.scale.setValue([152,73,125]);
    parentLayer.rotation.setValue(28); parentLayer.yRotation.setValue(14);
    c.layers.addCamera("Camera",[160,90]);
    var a=c.layers.addSolid([.2,.3,.4],"Subject",60,40,1);
    a.threeDLayer=true; a.setParentWithJump(parentLayer);
    a.scale.setValue([115,80,130]); a.rotation.setValue(15);
    a.anchorPoint.setValue([11,22,37]); a.position.setValue([29,25,48]);
    a.position.dimensionsSeparated=true;
    c.openInViewer(); for (var i=1;i<=c.numLayers;i++)c.layer(i).selected=false;
    a.selected=true; "ready";"""
    assert ask(d,EMPTY+make) == "ready"
    d.settle()
    def read_xyz():
        raw = ask(d,FIND.split("\n")[0]+'var a=c.layer("Subject");a.anchorPoint.value.concat(a.position.value).join(",");')
        return [float(v) for v in raw.split(",")]
    result["before"]=read_xyz()
    assert result["before"]==[11,22,37,29,25,48], result
    d.bae.shot("split XYZ before")
    d.menu("Layer","Transform","Center Anchor Point in Layer Content")
    d.settle()
    d.bae.shot("split XYZ after")
    result["after"]=read_xyz()
    expected=[30,20,0,41.110954,43.005234,-16.985244]
    assert len(result["after"])==6 and all(abs(x-y)<1e-4 for x,y in zip(result["after"],expected)), result


CLICK = """function readSetting(target, key) {
    return target[key];
}
(function(host) {
    host.orientation="column";
    host.alignChildren=["fill","top"];
    var b=host.add("button",undefined,"Read setting");
    b.onClick=function(){readSetting(null,"private-value");};
    host.layout.layout(true);host.layout.resize();
})(this);
"""


def callback(d, result):
    fields = ask(d, """[system.machineName,system.userName,system.osVersion].map(function(v){
        return typeof v==="string" && v.length>0;
    }).join(",");""")
    result["system"]=fields
    d.menu("Window","ReadSetting.jsx")
    assert until(lambda:d.rects("^Read setting$"),20,"button")
    d.settle()
    d.bae.shot("callback before")
    d.hand.click(d.middle("^Read setting$"))
    def seen():
        log = Path(d.bae.out,"bae.txt").read_text(encoding="utf-8",errors="replace")
        return next((line.split("script panel event: ",1)[1] for line in log.splitlines() if "script panel event: " in line and "readSetting()" in line),None)
    at=until(seen,12,"callback location")
    d.bae.shot("callback after")
    assert at and "private-value" not in at and "return " not in at, "missing or unsafe diagnostics"
    result["location"]=at
    assert "line 2" in at and "is null" in at and "cannot read […]" in at, at
    assert fields=="true,true,true", fields


def main():
    exe, out = map(lambda x: Path(x).resolve(),sys.argv[1:3])
    label=sys.argv[3]
    out.mkdir(parents=True,exist_ok=True)
    root=out.parent.parent/"work"/out.name
    own=root/"Test"/"文档"/"Adobe"/"After Effects 2026"/"User Presets"
    own.mkdir(parents=True)
    os.environ["OneDrive"]=str(root/"Test")
    project=root/"sample.aep"
    project.write_bytes(gzip.open(Path(SAMPLES).resolve().parent/"aep"/"eyes.aep.gz").read())
    panel=exe.parent/"Scripts"/"ScriptUI Panels"/"ReadSetting.jsx"
    if label=="Click":
        panel.parent.mkdir(parents=True,exist_ok=True)
        with panel.open("x", encoding="utf-8") as file:
            file.write(CLICK)
    result={"case":label,"ok":False}
    bae=Bae(str(exe),str(out),{"previews.cache_frames_when_idle":False})
    try:
        assert until(bae.endpoint,60,"endpoint")
        bae.prepared()
        bae.front()
        d=Mouse(bae,str(root/"picture.png"))
        print(d.open(str(project)),flush=True)
        bae.front()
        if label=="Click":
            callback(d,result)
        elif label=="XYZ":
            coords(d,result)
        else:
            drag(d,own,result,next(c for c in CASES if c[0]==label))
        result["ok"]=True
    except Exception as exc:
        result["error"]=repr(exc)
        bae.shot(label+" error")
        raise
    finally:
        bae.process.kill()
        bae.process.wait()
        if label=="Click":
            panel.unlink()
        (out/"report.json").write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding="utf-8")
        print(result,flush=True)


if __name__=="__main__":
    main()
