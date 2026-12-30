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
import os, re, sys, time, traceback
from bae_window import Bae, until
from use_mouse import Mouse, U
from press_keys import press

EN = "Normal|Dissolve|Dancing Dissolve|Darken|Multiply|Color Burn|Classic Color Burn|Linear Burn|Darker Color|Add|Lighten|Screen|Color Dodge|Classic Color Dodge|Linear Dodge|Lighter Color|Overlay|Soft Light|Hard Light|Linear Light|Vivid Light|Pin Light|Hard Mix|Difference|Classic Difference|Exclusion|Subtract|Divide|Hue|Saturation|Color|Luminosity|Stencil Alpha|Stencil Luma|Silhouette Alpha|Silhouette Luma|Alpha Add|Luminescent Premul".split("|")
ZH = "正常|溶解|动态抖动溶解|变暗|相乘|颜色加深|经典颜色加深|线性加深|较深的颜色|相加|变亮|屏幕|颜色减淡|经典颜色减淡|线性减淡|较浅的颜色|叠加|柔光|强光|线性光|亮光|点光|纯色混合|差值|经典差值|排除|相减|相除|色相|饱和度|颜色|发光度|模板 Alpha|模板亮度|轮廓 Alpha|轮廓亮度|Alpha 添加|冷光预乘".split("|")

def run(lang):
    height = U.GetSystemMetrics(1)
    assert height == int(sys.argv[2]), height
    os.environ["BAE_LANG"]=lang
    dest=os.path.abspath("blend/"+lang+str(height))
    os.makedirs(dest, exist_ok=True)
    b=Bae(os.path.abspath(sys.argv[1]),dest,{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        b.prepared(180)
        b.front()
        d=Mouse(b,os.path.join(dest,"unused.png"))
        setup=d.script("""
        var c=app.project.items.addComp("Modes",640,360,1,6,25);
        var l=c.layers.addSolid([0.3,0.6,0.9],"Card",100,100,1);
        c.openInViewer(); l.selected=true; "scene ready";
        """)
        assert "scene ready" in setup, setup[:300]
        names = EN if lang=="en" else ZH
        d.settle()
        press("F4")
        d.settle()
        b.shot("rows")
        cell = r"Card.* · (Mode|模式)$"
        if not d.rects(cell): print([x[0] for x in d.panels.read() if "Card" in x[0]],flush=True)
        d.hand.click(d.middle(cell))
        d.settle()
        time.sleep(2)
        b.shot("timeline")
        def collect(nodes):
            matched={}
            for name,l,t,r,bt in nodes:
                key = re.sub(r"\([A-Za-z]\)$","",name.split("\t")[0])
                if key in names and r>l and bt>t: matched[key]=(l,t,r,bt)
            return matched
        def verify(origin, items):
            print(origin,lang,height,items,flush=True)
            assert all(name in items for name in names[1:]), [n for n in names[1:] if n not in items]
            rows=[items[k] for k in names[1:]]
            assert min(r[1] for r in rows)>=0 and max(r[3] for r in rows)<=height, rows
            breaks=[i+2 for i,(a,b) in enumerate(zip(rows,rows[1:])) if b[1]<a[1]-3]
            print("column breaks",origin,breaks,flush=True)
            assert len(breaks)<=1 and all(k in [3,9,16,23,28,32,36] for k in breaks),breaks
            if height==768: assert breaks,origin
        timeline=collect(d.panels.read())
        def center(row):
            l,t,r,bt=row
            return ((l+r)/2,(t+bt)/2)
        if names[-1] in timeline:
            d.hand.click(center(timeline[names[-1]]))
            d.settle()
            time.sleep(2)
            b.shot("last-mode")
            print("selected",d.script("String(app.project.activeItem.layer(1).blendingMode)")[:260],flush=True)
        else:
            press("Esc")
        if lang=="en": d.menu("Layer","Blending Mode")
        else: translated_menu(d,"图层","混合模式")
        time.sleep(.8)
        b.shot("menu")
        native=collect(n for win in d.menus() for n in d.inside(win))
        press("Esc Esc")
        verify("timeline",timeline)
        verify("layer",native)
    except Exception:
        if "d" in locals():print([n[0] for n in d.panels.read() if "Card" in n[0] or n[0] in names][:55],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

failed=[]
for lang in ["zh","en"]:
    try: run(lang)
    except Exception:
        failed.append(lang)
        traceback.print_exc()
assert not failed, failed
