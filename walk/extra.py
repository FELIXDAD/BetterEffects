"""Extra captures on the disposable Windows runner. Only our own sample packages are installed."""
from pathlib import Path
import os, sys, time
from PIL import ImageGrab

root = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(root/"tools"/x) for x in ("windows", "market")]
import market_kinds as m
from check import Findings, viruses

original_details = m.details
def details(d, r):
    d.page("All Plug-ins")
    d.search("XFXConsole")
    d.bae.shot("website only")
    site = "^Visit Website XFXConsole$"
    r.add(bool(d.rects(site)) and not d.rects("^Install XFXConsole$"), "the card only has a link to the website")
    assert d.push("^XFXConsole$")
    d.settle()
    d.bae.shot("source not public")
    r.add(bool(d.rects(site)) and bool(d.rects("^Source Not Public$")) and not d.rects("^Install XFXConsole$"), "website and closed source label in details")
    d.hand.click(d.middle("^Back$"))
    d.settle()
    d.search("")
    d.close_market()
    original_details(d, r)
m.details = details

original_init = m.Person.__init__
def init(self, bae, picture, results):
    original_init(self, bae, picture, results)
    orig = bae.shot
    def shot(name):
        time.sleep(3.0)
        ImageGrab.grab()
        time.sleep(0.7)
        orig(name)
        def cover(plugin, x, y, width=640,height=360):
            file = Path(bae.out, plugin+".jpg")
            ImageGrab.grab(bbox=(x,y,x+width,y+height)).convert("RGB").save(file,quality=95,subsampling=0)
        if name == "the font in a text":
            cover("signal-dots",642,246)
        if name == "Night Harbor":
            cover("night-harbor",0,23)
            cover("night-harbor-tools",121,23)
            cover("night-harbor-timeline",0,672)
        if name in ("renamed","the script panel") and self.rects("^Rename$"):
            x,y = self.middle("^Rename$")
            cover("quick-rename-ready" if name=="the script panel" else "quick-rename",max(0,min(1280,int(x)-320)),max(32,min(672,int(y)-180)))
            cover("quick-rename-tight" if name=="the script panel" else "quick-rename-done", max(0,min(1600,int(x)-160)),max(25,min(852,int(y)-122)),320,180)
            cover("quick-rename-left",max(0,min(1280,int(x)-240)),max(32,min(672,int(y)-130)))
    bae.shot = shot
m.Person.__init__ = init
orig_make = m.plug_in
def make(name, color, file):
    orig_make(name,color,file)
    if color == m.PAINT:
        f=Findings()
        ok=viruses(Path(file).parent, f)
        print("Defender",ok,f.fine,f.look,f.wrong,flush=True)
        if f.wrong:
            raise RuntimeError("Defender reported a threat")
m.plug_in = make
m.COMP += "; var c=app.project.activeItem;for(var i=1;i<=c.numLayers;i++)c.layer(i).selected=false;1"
old_ask=m.ask
def answer(d,js):
    result=old_ask(d,js)
    if js==m.FONT_FILE: print("font path",str(result)[-85:],flush=True)
    return result
m.ask=answer
m.main()
