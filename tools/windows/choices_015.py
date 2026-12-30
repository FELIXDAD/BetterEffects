"""An empty home and self-made media in a Windows runner's own desktop."""
import os
import sys
import traceback
from PIL import Image
from bae_window import Bae, Results, until
from use_mouse import FIND, Mouse, press
from guides_and_axes import result


def click(d, name):
    key = "^" + name + "$"
    until(lambda: d.rects(key), 10, name)
    d.hand.click(d.middle(key))
    d.settle()


def project(d):
    press("Ctrl+Alt+Shift+K")
    click(d, "Time Display Style")
    d.bae.shot("time-display")
    click(d, "Frames")
    d.bae.shot("frames")
    assert d.rects("^Use Feet . Frames:")
    press("Esc")
    d.settle()


def folder(d):
    d.hand.click(d.row("Folder"), button="right")
    d.settle()
    d.bae.shot("solids-folder")
    click(d, "Solids Folder")
    d.hand.click(d.row("Folder"), button="right")
    d.settle()
    d.bae.shot("solids-chosen")
    press("Esc")
    d.settle()


def footage(d):
    d.hand.click(d.row("Picture"))
    d.settle()
    press("Ctrl+Alt+G")
    click(d, "Override Start Timecode:")
    d.bae.shot("override")
    assert d.rects("^Use Source Timecode from File:")
    press("Esc")
    d.settle()


def feather(d):
    d.ready('c.layer("Green").selected = true')
    d.hand.click(d.layer("Green"))
    d.settle()
    press("G")
    d.settle()
    press("G")
    d.settle()
    d.bae.shot("feather-tool")
    d.hand.drag(d.comp(300,215), d.comp(300,195))
    d.settle()
    d.hand.click(d.comp(300,195), button="right")
    d.settle()
    d.bae.shot("feather-menu")
    assert d.rects("^Hold$") and d.rects("^Edit Corner Angle")
    click(d, "Edit Tension...")
    d.bae.shot("tension")
    press("Esc")
    d.settle()
    press("V")
    d.settle()


def alpha(d):
    from bae_window import write

    before = int(result(d, "app.project.numItems"))
    path = os.path.join(os.path.dirname(d.picture), "edge.tga")
    Image.new("RGBA", (36, 24), (120, 45, 54, 153)).save(path)
    d.hand.click(d.row("Picture"))
    press("Ctrl+I")
    until(d.bae.dialog, 30, "Open dialog")
    write(path)
    press("Enter")
    until(lambda: not d.bae.dialog(), 30, "file chosen")
    until(lambda: d.rects("^The item has an unlabeled alpha channel"), 15, "Interpret alpha")
    d.settle()
    d.bae.shot("alpha-default")
    click(d, "Premultiplied - Matted With Color:")
    d.bae.shot("alpha-matted")
    press("Esc")
    d.settle()
    assert int(result(d, "app.project.numItems")) == before


def paragraph(d):
    d.ready('var l=c.layer("Words");l.selected=true;l.property("Transform").property("Position").setValue([200,150])')
    d.hand.click(d.layer("Words"))
    d.settle()
    press("Ctrl+7")
    d.settle()
    d.bae.shot("paragraph")
    click(d, "Right to left text direction")
    d.bae.shot("rtl")
    direction = FIND.splitlines()[0] + ' c.layer("Words").property("Source Text").value.direction'
    value = result(d, direction)
    print("direction", value, flush=True)
    assert int(value) == 10213
    click(d, "Left to right text direction")
    assert int(result(d, direction)) == 10212


def main():
    exe, out = map(os.path.abspath, sys.argv[1:3])
    os.makedirs(out, exist_ok=True)
    os.environ["BAE_LANG"] = "en"
    bae = Bae(exe, out, {"startup_repair.enable_home_screen":False, "previews.cache_frames_when_idle":False})
    results = Results()
    until(bae.endpoint,60,"endpoint")
    bae.prepared()
    bae.front()
    picture = os.path.join(out, "sample.gif")
    frames=[Image.new("RGB",(120,90),(i*25,130,0)) for i in range(10)]
    frames[0].save(picture,save_all=True,append_images=frames[1:],duration=100,loop=0)
    d = Mouse(bae,picture)
    d.scene()
    until(lambda: d.rects("“Blue” · Duration Bar$"),30,"Timeline")
    d.pace()
    for test in (project, folder, footage, alpha, feather, paragraph):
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
