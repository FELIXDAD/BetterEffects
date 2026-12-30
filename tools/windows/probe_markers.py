import os, sys, time, traceback
from PIL import Image, ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse
from collections import Counter

def luminance(c):
    def linear(channel):
        c=channel/255
        return c/12.92 if c<=0.04045 else ((c+0.055)/1.055)**2.4
    return sum(a*linear(b) for a,b in zip((.2126,.7152,.0722),c))

def contrast(a,b):
    hi,lo=sorted([luminance(a),luminance(b)],reverse=True)
    return (hi+.05)/(lo+.05)

def run(theme):
    dest = os.path.abspath("out/probe_markers/"+theme)
    os.makedirs(dest, exist_ok=True)
    b = Bae(os.path.abspath(sys.argv[1]), dest, {"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False,"appearance.color_theme":theme})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        b.prepared(180)
        b.front()
        d = Mouse(b,os.path.join(dest,"unused.png"))
        setup = d.script("""
        var c=app.project.items.addComp("Marker visibility",640,360,1,6,25);
        function row(name) {
          var layer=c.layers.addSolid([0.3,0.6,0.9],name,100,100,1);
          var m=new MarkerValue("@car   Marker duration");
          m.duration=2; layer.marker.setValueAtTime(1,m);
          var shortCue=new MarkerValue("Stop   Marker");
          shortCue.duration=.08; layer.marker.setValueAtTime(4,shortCue);
        }
        row("Unselected"); row("Selected"); c.openInViewer(); "scene ready";
        """)
        assert "scene ready" in setup, setup[:300]
        d.settle()
        for i in range(1,17):
            state=d.script("""
                var c=app.project.activeItem;
                c.layer(1).label=c.layer(2).label=%d;
                c.layer(2).selected=false; c.layer(1).selected=true;
                "label="+c.layer(2).label;
            """%i)
            assert "label="+str(i) in state, state[:300]
            d.settle()
            time.sleep(2.0)
            bounds=d.rects(r"Marker · @car.* · [0-9]")
            if len(bounds)!=2:
                bounds=d.rects(r"@car(?!.*Duration)")
            assert len(bounds)==2,bounds
            scale=b.scale()
            image=ImageGrab.grab()
            x0,y0,_,_=bounds[0]
            clip=(max(int(x0-360*scale),0), max(0,int(y0-64*scale)),image.width,min(int(bounds[-1][3]+32*scale),image.height))
            image.crop(clip).save(os.path.join(dest,"label-%02d.png"%i))
            if i in (1,15): b.shot("full-%02d"%i)
            for row, (l,t,r,bot) in enumerate(bounds):
                y=round((t+bot)/2)
                region=image.crop((int(r+4*scale),int(y-4*scale),int(r+69*scale),int(y+4*scale)))
                counts=Counter(region.getdata())
                back=counts.most_common(1)[0][0]
                ink=max((c for c,n in counts.items() if n>=2),key=lambda col:contrast(back,col))
                ratio=contrast(ink,back)
                print(theme,"label",i,"row",row,"background",back,"ink",ink,"contrast",round(ratio,3),flush=True)
                sample.append((ratio,theme,i,row))
    except Exception:
        if "d" in locals():print([n[0] for n in d.panels.read() if "Marker" in n[0] or "@car" in n[0]][:75],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

os.environ["BAE_LANG"]="en"
sample=[]
for theme in ("darkest","light"):
    try: run(theme)
    except Exception: traceback.print_exc()
assert len(sample)==64,len(sample)
print("lowest sampled ratio",min(sample))
assert min(sample)[0]>=4.5,[entry for entry in sample if entry[0]<4.5]

print("RESULT ok markers")
print("RESULT failed: 0")
