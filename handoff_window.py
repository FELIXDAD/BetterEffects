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
from bae_window import Bae, until, HOME_NEW_PROJECT, click
from press_keys import press
from change_scale import scale

sys.stdout.reconfigure(encoding="utf-8")
exe = str(Path(sys.argv[1]).resolve())
old = str(Path(sys.argv[2]).resolve())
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
                pic.rename(folder / "hidden.data")
                bae.front()
                for kind in ["package","collect"]:
                    english = language=="en"
                    label = ("Package Project" if english else "打包项目") if kind=="package" else ("Collect Files" if english else "收集文件")
                    desk.menu("File" if english else "文件","Dependencies" if english else "整理工程(文件)",label)
                    time.sleep(3)
                    bae.shot(kind)
                    labels = [v[0] for v in desk.panels.read() if any(t in v[0] for t in ("Missing","Anyway","仍然","缺少","查找文件","Find File"))]
                    print(folder.name, kind, "labels", labels, flush=True)
                    press("Enter")
                    time.sleep(1)
                    if bae.dialog():
                        errors.append(str(folder.name)+" "+kind+" accepted missing files via Enter")
                        press("Esc")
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
try:
    os.environ["BAE_LANG"]="en"
    pic = out / "colour.png"
    Image.new("RGB",(32,32),(173,52,16)).save(pic)
    project = out / "film.bae"
    maker.MAKE = "app.newProject();" + script % json.dumps(pic.as_posix()) + 'app.project.save(new File(%s)); "saved";'
    print("made",maker.make(exe,str(out/"maker"),str(project)),flush=True)
    assert project.exists(), "missing film"
    before = render(exe,project,"before")
    archive = out / "film.baez"
    print(invoke(exe,"pack",project,"-o",archive,"--json").decode("utf-8","replace")[-950:])
    pic.rename(out / "hidden.data")
    project.rename(out / "hidden.bae")
    assert before == render(exe,archive,"after"), "moved frames differ"
    assert before == render(old,archive,"legacy"), "0.2.18 frames differ"
    print("3 frames matched in current and legacy readers",flush=True)
    partial = out / "partial.baez"
    with zipfile.ZipFile(out/"hidden.bae") as reader, zipfile.ZipFile(project,"x") as writer:
        for name in reader.namelist():
            if not name.startswith("assets/"):
                writer.writestr(name,reader.read(name))
    missing = subprocess.run([exe,"pack",project,"-o",partial,"--json"],capture_output=True,timeout=160,env=dict(os.environ,BAE_HOME=str(out / "cli")))
    print("missing:",missing.returncode,missing.stderr[-700:],flush=True)
    assert missing.returncode != 0 and not partial.exists(), "missing assets accepted silently"
    report = json.loads(invoke(exe,"pack",project,"-o",partial,"--allow-missing","--json"))
    assert report["stats"]["missing"] > 0 and partial.is_file(), "explicit partial export failed"
    print("missing assets blocked by default and accepted with explicit consent",flush=True)
except Exception as error:
    print("cli:",repr(error),flush=True)
    errors.append(str(error))
if errors:
    raise RuntimeError(errors)
