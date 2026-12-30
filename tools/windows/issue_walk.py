"""Exercise reviewed fixes on an isolated CI desktop and generated media."""
import json
import os
import sys
import traceback
from PIL import Image, ImageChops, ImageGrab
from bae_window import Bae, Results, until
from use_mouse import Mouse, press
from guides_and_axes import result


def composition_keys(d):
    x, y = d.comp(0, 0)
    d.hand.click(d.layer("Blue"))
    d.settle()
    w, h = d.comp(400, 300)
    box = tuple(map(round, (x, y, w, h)))
    before = ImageGrab.grab(box).convert("RGB")
    press("'")
    d.settle()
    d.bae.shot("guides")
    after = ImageGrab.grab(box).convert("RGB")
    assert ImageChops.difference(after, before).getbbox(), "no change from timeline"
    press("'")
    d.settle()


def folder_drop(d):
    def parent():
        return result(d, 'var a; for(var i=1;i<=app.project.numItems;i++){var it=app.project.item(i); if(it.name=="Picture") a=it.parentFolder.id;} a')
    before = parent()
    d.hand.drag(d.row("Picture"), d.middle("^New Folder$"))
    d.settle()
    d.bae.shot("new-folder")
    press("Esc")
    d.settle()
    assert before != parent(), "no change of folder"
    press("Ctrl+Z")
    d.settle()
    assert before == parent(), "undo did not restore parent"


def edge_drag(d):
    d.ready('c.layer("Red").selected = true')
    d.show("Red", "U", "Position · Keyframe")
    d.hand.click(d.layer("Red"))
    d.settle()
    # One zoom keeps the 2s key on screen. At two, only 1s remains visible.
    for _ in range(2):
        press("=")
        d.settle()
    keys = d.show("Red", "U", "Position · Keyframe")
    print("before edge", keys, flush=True)
    assert len(keys) == 1, "the second key must start off screen"
    x0, y0, _, y1 = keys[0]
    y = (y0 + y1)/2
    d.bae.shot("before-edge")
    d.hand.drag((x0-20, y-4), (d.hand.size[0]-1, y+4), hold=4)
    d.settle()
    d.bae.shot("after-edge")
    found = json.loads(d.selection())["keyframes"]
    print("edge keys", found)
    assert len(found) == 2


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
    for test in (composition_keys, folder_drop, edge_drag, viewer_drop):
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
