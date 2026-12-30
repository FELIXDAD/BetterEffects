import os, sys, time, traceback
from bae_window import Bae, until
from use_mouse import Mouse
from press_keys import press

def run(lang):
    os.environ["BAE_LANG"] = lang
    dest = os.path.abspath("precomps/"+lang)
    os.makedirs(dest, exist_ok=True)
    b = Bae(os.path.abspath(sys.argv[1]), dest, {"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        b.prepared(180)
        b.front()
        d = Mouse(b,os.path.join(dest,"unused.png"))
        setup = d.script("""
        var inner = app.project.items.addComp("NestedFilm",320,180,1,2,25);
        inner.layers.addSolid([1,0.2,0.2],"Ruby",72,72,1,2);
        var film = app.project.items.addComp("FinalFilm",320,180,1,2,25);
        var inst = film.layers.add(inner);
        inst.name = "SelectedInstance";
        inst.marker.setValueAtTime(0.25, new MarkerValue("Beat"));
        inst.motionBlur = true;
        inst.position.setValueAtTime(0,[160,90]);
        inst.position.setValueAtTime(1,[205,90]);
        film.motionBlur = true;
        film.openInViewer();
        "nested";
        """)
        assert "nested" in setup, setup[:300]
        d.settle()
        def expand():
            d.hand.click(d.middle("^.*“SelectedInstance”$"))
            d.settle()
            press("Ctrl+Shift+G")
            d.settle()
        time.sleep(3)
        b.shot("before")
        expand()
        time.sleep(3)
        b.shot("after")
        d.middle("^.*“Ruby”$")
        state=d.script("""
        var c=app.project.activeItem;
        [c.numLayers,c.layer(1).label,c.layer(1).marker.numKeys,c.layer(2).motionBlur,c.layer(2).parent.index].join("|");
        """)
        print(lang,state[:240],flush=True)
        assert "2|9|1|true|1" in state, state[:240]
        press("Ctrl+Z")
        d.settle()
        d.middle("^.*“SelectedInstance”$")
        time.sleep(3)
        b.shot("undo")
        change=d.script("""
        var p=app.project.activeItem.layer(1).source.layer(1).position;
        p.setValueAtTime(0,[160,90]);p.setValueAtTime(1,[125,90]);"moves";
        """)
        assert "moves" in change, change[:240]
        expand()
        time.sleep(3)
        b.shot("warning")
        d.middle("^(Un-precompose Anyway|仍然解开)$")
        press("Esc")
        d.settle()
        d.middle("^.*“SelectedInstance”$")
    except Exception:
        if "d" in locals():print([n[0] for n in d.panels.read() if "Ruby" in n[0] or "SelectedInstance" in n[0]][:75],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

failed=[]
for lang in ["en","zh"]:
    try:
        run(lang)
    except Exception:
        failed.append(lang)
        traceback.print_exc()
assert not failed, failed
