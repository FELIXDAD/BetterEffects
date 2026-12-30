def translated_menu(d, root, entry):
    import re
    x,y=d.middle("^"+root+r"(?:\s*\([A-Za-z]\))?$",(0,20,700,50))
    d.hand.click((x,y))
    time.sleep(2)
    items=[n for w in d.menus() for n in d.inside(w)]
    print("available menus", [n[0] for n in items], flush=True)
    matches=[n for n in items if re.search("^"+entry+r"(?:\s*\([A-Za-z]\))?(?:…|\.\.\.)?(?:\t.*)?$", n[0])]
    assert matches,entry
    _,l,t,r,bot=matches[0]
    d.hand.go((x,(t+bot)/2))
    if entry=="混合模式":
        d.hand.put((l+r)/2,(t+bot)/2)
    else:
        d.hand.click(((l+r)/2,(t+bot)/2))
    time.sleep(3)
    d.settle()
import os, sys, time, traceback
from bae_window import Bae, until
from use_mouse import Mouse
from press_keys import press

def run(lang):
    os.environ["BAE_LANG"] = lang
    dest = os.path.abspath("shots/"+lang)
    os.makedirs(dest, exist_ok=True)
    b = Bae(os.path.abspath(sys.argv[1]), dest, {"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        b.prepared(180)
        b.front()
        d = Mouse(b,os.path.join(dest,"unused.png"))
        def shot(name):
            time.sleep(2)
            b.shot(name)
        setup = d.script("""
        var c=app.project.items.addComp("Film",640,360,1,2,25);
        var l=c.layers.addSolid([0.3,0.6,0.9],"Card",120,96,1);
        var s=l.property("ADBE Layer Styles");
        s.property("dropShadow/enabled").enabled=true;
        s.property("outerGlow/enabled").enabled=true;
        c.openInViewer(); "scene ready";
        """)
        assert "scene ready" in setup, setup[:300]
        d.settle()
        def tap(pattern):
            d.hand.click(d.middle(pattern))
            d.settle()
        def verify(glow):
            state=d.script("""
            var film=app.project.activeItem;
            if(film.numLayers!==1)throw Error("wrong layer count");
            var l=film.layer(1);var s=l.property("ADBE Layer Styles");
            [l.name,s.property('dropShadow/enabled').enabled,s.property('outerGlow/enabled').enabled].join("|");
            """)
            print(lang,state[:320],flush=True)
            assert "Card|true|"+str(glow).lower() in state, state[:320]
        def select(item): return "· ("+item+") · (Select|选择)$"
        styles="· (Layer Styles|图层样式)$"
        glow=select("Outer Glow|外发光")
        shadow=select("Drop Shadow|投影")
        def reveal():
            if not d.rects(styles): tap("Card.*· (Expand|展开)$")
            if not d.rects(glow): tap(styles)
            d.middle(glow)
            d.middle(shadow)
        reveal()
        for key in ["Clear"]:
            tap(glow)
            shot(key+"_before")
            if key=="Clear":
                translated_menu(d,"编辑","清除")
            else:
                press(key)
            d.settle()
            verify(False)
            shot(key+"_after")
            assert not d.rects(glow)
            d.middle(shadow)
            press("Ctrl+Z")
            d.settle()
            verify(True)
            reveal()
            shot(key+"_undo")
        for item in ["Transform|变换","Blending Options|混合选项"]:
            tap(select(item))
            press("Delete")
            d.settle()
            verify(True)
            shot("protected")
    except Exception:
        if "d" in locals():print([n[0] for n in d.panels.read() if "Card" in n[0]][:75],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

failed=[]
for lang in ["zh"]:
    try:
        run(lang)
    except Exception:
        failed.append(lang)
        traceback.print_exc()
assert not failed, failed
