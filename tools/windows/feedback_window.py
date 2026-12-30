"""Run from tools/windows on an isolated Windows runner."""
import json
import os
import sys
import traceback
from pathlib import Path

from panels_remember import ready
from save_window import choose
from use_mouse import press, PROJECT


def selection(bae, d):
    print(d.script("""
var c = app.project.items.addComp("MOUSE", 400, 300, 1, 4, 25);
function solid(name, color, x) {
    var s = c.layers.addSolid(color, name, 60, 60, 1, 4);
    s.property("Transform").property("Position").setValue([x, 80]);
    return s;
}
var red = solid("Red", [1,0,0], 300);
red.threeDLayer = true;
var blue = solid("Blue", [0,0,1], 100);
c.openInViewer(); "ready";
"""))
    layers = lambda: json.loads(d.selection())["layers"]
    for mode, setup in [
        ("solo", 'c.layer("Blue").solo = true;'),
        ("eye", 'c.layer("Blue").solo = false; c.layer("Red").enabled = false;'),
    ]:
        d.ready(setup)
        d.hand.click(d.comp(300, 80))
        d.settle()
        assert not layers(), (mode, "click", layers())
        d.hand.click(d.comp(100, 80))
        d.settle()
        wanted = layers()
        assert len(wanted) == 1, wanted
        d.hand.drag(d.comp(20, 20), d.comp(370, 145))
        d.settle()
        bae.shot(mode)
        print(mode, "marquee", layers(), "expected", wanted, flush=True)
        assert layers() == wanted
        d.hand.click(d.layer("Red"))
        d.settle()
        assert len(layers()) == 1 and layers() != wanted, (mode, "timeline", layers())


def folders(bae, d):
    path = (Path(bae.out).resolve() / "Folders.bae")
    file = f"new File({json.dumps(path.as_posix())})"
    print(d.script("""
var a = app.project.items.addFolder("A01");
var b = app.project.items.addFolder("B02");
app.project.items.addFolder("ChildA").parentFolder = a;
app.project.items.addFolder("ChildB").parentFolder = b;
"folders";
"""))
    d.settle()
    def fold(name, arrow):
        d.hand.click(d.row(name))
        d.settle()
        press(arrow)
        d.settle()
    def state():
        return [bool(d.rects("^Child" + letter + "$", PROJECT)) for letter in "AB"]
    fold("A01", "Left")
    fold("B02", "Right")
    bae.shot("folders-before")
    assert state() == [False, True], state()
    print(d.script(f'app.project.save({file}); "saved";'))
    d.settle()
    assert path.exists(), "project not saved"
    fold("B02", "Left")
    fold("A01", "Right")
    assert state() == [True, False], state()
    press("Ctrl+Alt+N")
    d.settle()
    choose(bae, path)
    d.settle()
    bae.shot("folders-reopened")
    assert state() == [False, True], state()


if __name__ == "__main__":
    os.makedirs(sys.argv[2], exist_ok=True)
    bae, d = ready(os.path.abspath(sys.argv[1]), sys.argv[2], comp=False)
    failed = []
    try:
        for check in [selection, folders]:
            try:
                check(bae, d)
                print("PASS", check.__name__, flush=True)
            except Exception:
                failed.append(check.__name__)
                bae.shot("failed-" + check.__name__)
                traceback.print_exc()
    finally:
        bae.process.kill()
    assert not failed, failed
