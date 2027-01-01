"""Capture actual preference dialogs in the running Windows client."""
import os, re, time, sys, ctypes as C, ctypes.wintypes as W
from pathlib import Path
from PIL import ImageChops, ImageGrab, Image
from bae_window import Bae,U,until
assert os.environ.get("GITHUB_ACTIONS")=="true" and os.name=="nt"
pages=re.findall('Page { id: "([^"]+)"', Path("crates/bae-prefs/src/pages.rs").read_text(encoding="utf-8"))
assert len(pages)>=19
missing={"zh-CN-100": ["labels", "video", "folders", "about", "memory_cpu-fold"], "zh-CN-150": ["3d", "updates", "about"], "en-100": ["previews", "updates", "about"], "en-150": ["composition", "scripting_expressions", "updates", "about"]}
out=Path("screenshots/preferences")
out.mkdir(parents=True,exist_ok=True)
root=Path("window-pages").resolve()
U.ClientToScreen.argtypes=[W.HWND,C.POINTER(W.POINT)]
problems=[]
def exercise(lang,scale):
    label=lang+"-"+str(round(scale*100))
    folder=root/label
    folder.mkdir(parents=True)
    signal=folder/"page.txt"
    rectfile=Path(str(signal)+".rect")
    wide=Path(str(signal)+".wide")
    os.environ.update(BAE_LANG=lang,PREF_SCALE=str(scale),PREF_PROBE=str(signal))
    app=Bae(str(Path("target/debug/bae.exe").resolve()),str(folder),{"startup_repair.enable_home_screen":False,"appearance.language":lang,"previews.cache_frames_when_idle":False})
    try:
        app.front()
        U.SetCursorPos(4,4)
        def take(page):
            wide.unlink(missing_ok=True)
            signal.write_text(page)
            def ready():
                try:
                    record=rectfile.read_text().split()
                    if len(record)!=6 or record[0]!=page.split("-")[0] or abs(float(record[1])-scale)>0.01:return
                    x,y,r,b=(round(float(v)) for v in record[2:])
                    if r-x>890*scale and b-y>250*scale:return x,y,r,b
                except (OSError,ValueError):pass
            end=time.monotonic()+15
            while not ready() and time.monotonic()<end:time.sleep(.12)
            time.sleep(.8)
            box=ready()
            assert box,(label,page,rectfile.read_text() if rectfile.exists() else "no rectangle")
            p=W.POINT()
            U.ClientToScreen(app.window,C.byref(p))
            x,y,r,b=box
            im=ImageGrab.grab().convert("RGB")
            assert 0<=p.x+x<p.x+r<=im.width and 0<=p.y+y<p.y+b<=im.height,(box,p.x,p.y,im.size)
            shot=im.crop((p.x+x,p.y+y,p.x+r,p.y+b))
            # The software compositor can lag the UI tree by several frames.
            # Wait for the selection rectangle of the requested page to be presented.
            x0=round(210*scale)
            y0=round((68+24*pages.index(page.split('-')[0]))*scale)
            until=time.monotonic()+12
            while shot.getpixel((x0,y0))!=(42,42,42) and time.monotonic()<until:
                time.sleep(.25)
                shot=ImageGrab.grab((p.x+x,p.y+y,p.x+r,p.y+b)).convert('RGB')
            shot.save(out/f"{page}-{label}.png")
            assert shot.getpixel((x0,y0))==(42,42,42), "not presented yet"
            assert max(a[1]-a[0] for a in shot.getextrema())>=90
            print("RESULT window",label,page,shot.size,wide.read_text(encoding='utf-8') if wide.exists() else "",flush=True)
            return shot
        for page in missing[label]+(["memory_cpu","export"] if scale==1 else []):
            try:
                first=take(page)
                if wide.exists() and not page.endswith("-fold"):
                    alt=take(page+"-40")
                    print("RESULT 40 percent",label,page,ImageChops.difference(first,alt).getbbox(),flush=True)
            except Exception as error:
                print("RESULT window failure",label,page,repr(error),flush=True)
                problems.append((label,page))
                if not rectfile.exists() or app.process.poll() is not None:break
    finally:
        if app.process.poll() is None:app.process.kill()
        app.process.wait(10)
for scale in (1,1.5):
    for lang in ("zh-CN","en"):exercise(lang,scale)
assert not problems,problems
