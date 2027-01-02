"""Temporary Windows acceptance exercise for the two delivery dialogs."""
import json
import os
from pathlib import Path
import subprocess
import zipfile
import sys
import time
from PIL import Image

sys.path.insert(0, "tools/windows")
from use_mouse import Mouse
import no_card_styles as maker
from bae_window import Bae, until, HOME_NEW_PROJECT, click, write, U, W
import ctypes as C
from press_keys import press
from change_scale import scale

sys.stdout.reconfigure(encoding="utf-8")
exe = str(Path(sys.argv[1]).resolve())

out = Path("checks").resolve()
out.mkdir(exist_ok=True)
original_scale = scale()
errors = []
script = """
var comp = app.project.items.addComp("Preview", 160, 90, 1, 0.125, 24);
var clip = app.project.importFile(new ImportOptions(new File(%s)));
var layer = comp.layers.add(clip);
layer.position.setValueAtTime(0,[40,45]);
layer.position.setValueAtTime(2/24,[100,45]);
"""
def invoke(binary, *args):
    run = subprocess.run([binary, *args], env=dict(os.environ, BAE_HOME=str(out / "cli")), capture_output=True, timeout=160)
    if run.returncode:
        raise RuntimeError((run.stdout + run.stderr).decode("utf-8", "replace")[-900:])
    return run.stdout
def render(binary, project, name):
    pixels = []
    for frame in range(3):
        path = out / (name + str(frame) + ".png")
        invoke(binary, "render", project, "--comp", "Preview", "--frame", str(frame), "-o", str(path), "--json")
        pixels.append(Image.open(path).convert("RGBA").tobytes())
    assert len(set(pixels)) == 3, "blank or static scene"
    return pixels

try:
    for language in ["en", "zh-CN"]:
        os.environ["BAE_LANG"] = language
        for dpi in [100, 150]:
            folder = out / f"{language}-{dpi}"
            folder.mkdir(exist_ok=True)
            scale(dpi)
            time.sleep(2)
            pic = folder / "plate.png"
            Image.new("RGB",(32,32),(173,52,16)).save(pic)
            project = folder / "film.bae"
            bae = Bae(exe,str(folder),{"previews.cache_frames_when_idle":False})
            try:
                until(bae.endpoint,60,"endpoint")
                bae.prepared(seconds=90)
                bae.front()
                click(*bae.at_points(HOME_NEW_PROJECT))
                time.sleep(3)
                assert abs(bae.scale()*100 - dpi)<1, (folder.name,bae.scale())
                desk = Mouse(bae,str(pic))
                scene = script % json.dumps(pic.as_posix())
                print(desk.script(scene+'comp.openInViewer(); "ready";'),flush=True)
                time.sleep(3)
                moved = out / ("found-" + folder.name)
                moved.mkdir(exist_ok=True)
                pic.rename(moved / pic.name)
                bae.front()
                for kind in ["package","collect"]:
                    english = language=="en"
                    label = ("Package Project" if english else "打包项目") if kind=="package" else ("Collect Files" if english else "收集文件")
                    if english:
                        desk.menu("File", "Dependencies", label)
                    else:
                        x, y = desk.middle(r"^文件", (0,20,700,50))
                        desk.hand.click((x,y))
                        for depth,want in enumerate([("整理工程","依赖","Dependencies"),(label,"Package Project" if kind=="package" else "Collect Files")]):
                            desk.settle()
                            def entries():
                                return [item for w in desk.menus() for item in desk.inside(w) if item[0].startswith(want)]
                            items=until(entries,8,None)
                            if not items:
                                print("labels", [item[0] for w in desk.menus() for item in desk.inside(w)])
                                raise RuntimeError(("menu not found",want))
                            _, left, top, right, bottom=items[-1]
                            desk.hand.go((left+30,y) if depth else (x,(top+bottom)/2))
                            x,y=(left+right)/2,(top+bottom)/2
                            desk.hand.click((x,y))
                        desk.settle()
                    time.sleep(3)
                    find = desk.middle(r"^(Find Files|查找文件)")
                    desk.hand.click(find)
                    assert until(bae.dialog,20,"folder selector"), "folder selector missing"
                    time.sleep(2)
                    press("Ctrl+L")
                    time.sleep(0.5)
                    write(str(moved))
                    time.sleep(0.5)
                    press("Enter")
                    time.sleep(2)
                    if dlg := bae.dialog():
                        rect = W.RECT()
                        U.GetWindowRect(W.HWND(dlg), C.byref(rect))
                        buttons = [n for n in desk.inside(dlg) if "Select Folder" in n[0] and n[3]>n[1]]
                        if buttons:
                            _,left,top,right,bottom = buttons[-1]
                            point = ((left+right)/2,(top+bottom)/2)
                        else:
                            point = (rect.right - 172*bae.scale(), rect.bottom - 30*bae.scale())
                        print("Choose folder", buttons, point,flush=True)
                        desk.hand.click(point)
                    assert until(lambda:not bae.dialog(),15,"folder selected"), "could not choose directory"
                    time.sleep(3)
                    bae.shot(kind)
                    labels = [v[0] for v in desk.panels.read() if any(t in v[0] for t in ("file(s)","个文件","Anyway","仍然","查找文件","Find File"))]
                    print(folder.name, kind, "labels after search", labels, flush=True)
                    if any(n in ("Export Anyway","仍然导出") for n in labels) or not any("1 file(s)" in n or "1 个文件" in n for n in labels):
                        errors.append("plate was not recovered for "+folder.name+" "+kind)
                    press("Esc")
                    time.sleep(1)
            except Exception as error:
                print(folder.name, str(error), flush=True)
                bae.shot("problem")
                errors.append(str(error))
            finally:
                bae.process.kill()
                bae.process.wait(30)
finally:
    scale(original_scale)
if errors:
    raise RuntimeError(errors)
