"""Exercise reviewed fixes on an isolated CI desktop and generated media."""
import json
import os
import sys
import traceback
from PIL import Image, ImageChops, ImageGrab
from bae_window import Bae, Results, until
from use_mouse import Mouse, press
from guides_and_axes import result


def viewer_drop(d):
    d.ready()
    d.hand.click(d.layer("Green"))
    press("Ctrl+W")
    d.settle()
    until(lambda: d.rects("New Composition.*From Footage") or d.rects("From Footage"), 8, "empty viewer")
    d.bae.shot("empty")
    d.hand.drag(d.row("Picture"), d.middle("From Footage"))
    d.settle()
    d.bae.shot("new-composition")
    state = result(d, 'var item=app.project.activeItem;[item.width,item.height,item.numLayers,item.layer(1).source.name].join("/")')
    assert state == "320/180/1/Picture", state


def file_drop(d):
    import subprocess
    import time
    from press_keys import Panels
    from use_mouse import U
    folder = os.path.join(os.path.dirname(d.picture), "drop")
    os.makedirs(folder, exist_ok=True)
    Image.new("RGB",(360,240),(50,100,150)).save(os.path.join(folder,"dropped.png"))
    d.hand.click(d.layer("Picture"))
    press("Ctrl+W")
    d.settle()
    until(lambda: d.rects("From Footage"), 8, "empty viewer")
    dest = d.middle("From Footage")
    subprocess.Popen(["explorer.exe", folder])
    explorer = until(lambda: U.FindWindowW("CabinetWClass", None), 30, "Explorer")
    U.MoveWindow(explorer, 1210, 100, 670, 420, True)
    U.SetWindowPos(explorer, -1, 0, 0, 0, 0, 3)
    time.sleep(2)
    try:
        f = until(lambda: [r for r in Panels(explorer).read() if r[0].startswith("dropped")], 20, "file")[-1]
        d.hand.drag(((f[1]+f[3])/2, (f[2]+f[4])/2), dest, hold=1)
        time.sleep(2)
    finally:
        U.PostMessageW(explorer, 0x10, 0, 0)
    d.settle()
    d.bae.shot("from-explorer")
    state = result(d, 'var item=app.project.activeItem;[item.width,item.height,item.numLayers].join("/")')
    assert state == "360/240/1", state


def main():
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    bae = Bae(exe, out, {"startup_repair.enable_home_screen":False, "previews.cache_frames_when_idle":False})
    results = Results()
    until(bae.endpoint,60,"endpoint")
    bae.prepared()
    bae.front()
    picture = os.path.join(out, "sample.png")
    Image.new("RGB",(320,180),(40,165,203)).save(picture)
    d = Mouse(bae,picture)
    d.scene()
    until(lambda: d.rects("“Blue” · Duration Bar$"),30,"Timeline")
    d.pace()
    for test in (viewer_drop, file_drop):
        try:
            test(d)
            results.add(True,test.__name__)
        except Exception as error:
            traceback.print_exc()
            bae.shot(test.__name__ + "-error")
            results.add(False,str(error))
            press("Esc")
            d.settle()
    results.end(bae)


if __name__=="__main__":
    main()
