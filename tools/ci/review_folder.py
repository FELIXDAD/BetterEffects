"""Targeted native window checks, only for an unattended Windows Actions desktop."""
from pathlib import Path
import math
import os
import sys
import time
import traceback

if os.name != "nt" or os.getenv("GITHUB_ACTIONS") != "true":
    raise SystemExit("Use only on an unattended Windows runner.")
sys.path.insert(0, str(Path("tools/windows").resolve()))
from bae_window import Bae, Results, until, write
from change_scale import scale
from guides_and_axes import result
from use_mouse import EMPTY, VIEWER, Mouse, middle, press
from PIL import Image, ImageGrab


def launch(exe, out, lang):
    out.mkdir(parents=True, exist_ok=True)
    os.environ["BAE_LANG"] = lang
    bae = Bae(str(exe), str(out), {"previews.cache_frames_when_idle": False,
                                   "startup_repair.enable_home_screen": False})
    assert until(bae.endpoint, 75, "endpoint")
    bae.prepared()
    bae.front()
    return Mouse(bae, str(out / "fixture.png"))


def require(fn, label, timeout=30):
    value = until(fn, timeout, None)
    if not value:
        raise AssertionError("Missing " + label)
    return value


def controls(d, window):
    p=d.panels
    items=p.a.ElementFromHandle(window).FindAllBuildCache(4,p.a.CreateTrueCondition(),p.request)
    result=[]
    for i in range(items.Length):
        e=items.GetElement(i)
        r=e.CachedBoundingRectangle
        if r.right<=r.left or r.bottom<=r.top:
            continue
        result.append((e.CachedControlType, e.CachedName, (r.left,r.top,r.right,r.bottom), e))
    return result


def value(e):
    return str(e.GetCurrentPropertyValue(30045))


def select_folder(d, name):
    d.hand.click(d.middle(r" · (Output To|输出到|输出至)$"))
    dialog=require(d.bae.dialog,"native save dialog")
    items=controls(d,dialog)
    options=[(r,e) for ty,n,r,e in items if ty==50002 and n in ("Save in subfolder","保存到子文件夹")]
    d.bae.shot("folder-before-edit")
    print("custom controls", [(ty,n,r,bool(e.CurrentIsEnabled)) for ty,n,r,e in items if ty in (50002,50004)], flush=True)
    assert options, "subfolder checkbox unavailable"
    box,check=options[0]
    fields=[(abs(r[1]-box[3]),r,e) for ty,n,r,e in items if ty==50004 and r[1]>=box[1]]
    assert fields,"no edit box below checkbox"
    _,field,edit=min(fields,key=lambda t:t[0])
    print("box",box,"field",field,"default",value(edit),"enabled",bool(edit.CurrentIsEnabled),flush=True)
    return dialog,box,check,field,edit


def checked(box):
    return bool(box.GetCurrentPropertyValue(30086))


def crop(out, name, box, field):
    left=min(field[0],box[0])-20
    top=box[1]-12
    right=max(field[2],box[2])+20
    bottom=field[3]+12
    ImageGrab.grab((left,top,right,bottom)).save(out/(name+".png"))


def subfolder(d, checks, lang, dpi):
    out = Path(d.bae.out)
    d.tool("Selection Tool") if lang == "en" else None
    d.script('var c=app.project.items.addComp("Motion",160,96,1,0.1,10);'
             'c.layers.addSolid([1,0,0],"Box",160,96,1);c.openInViewer();1;')
    d.settle()
    press("Ctrl+M")
    d.settle()
    full = lang=="en" and dpi==100
    if full:
        for label in (r" · Output Module$",r"^(H\.264|PNG Sequence)$","^Animated GIF$","^OK$"):
            d.hand.click(d.middle(label,which=-1))
            d.settle()
    d.bae.shot("queue")
    dlg,box,check,field,edit=select_folder(d,"Motion")
    expected = 17 if dpi == 100 else 25
    def verify_left(what,box,field):
        dx=field[0]-box[0]
        checks.add(abs(dx-expected)<=1, f"{what} offset {dx} expected {expected}")
    crop(out,"initial",box,field)
    verify_left("initial",box,field)
    d.bae.shot("opened")
    checks.add(value(edit)=="Motion","default folder = "+value(edit))
    click=lambda: d.hand.click((box[0]+7*d.bae.scale(),(box[1]+box[3])/2))
    if checked(check):
        click()
    checks.add(not checked(check) and not edit.CurrentIsEnabled,"off disables folder name")
    time.sleep(.25)
    r=edit.CurrentBoundingRectangle
    field=(r.left,r.top,r.right,r.bottom)
    verify_left("off",box,field)
    crop(out,"off",box,field)
    click()
    checks.add(checked(check) and edit.CurrentIsEnabled,"click enables folder name")
    d.hand.click(middle(field))
    press("Ctrl+A")
    write("Delivery")
    time.sleep(.5)
    checks.add(value(edit)=="Delivery","typed name = "+value(edit))
    r=edit.CurrentBoundingRectangle
    field=(r.left,r.top,r.right,r.bottom)
    verify_left("on",box,field)
    crop(out,"on",box,field)
    d.bae.shot("renamed")
    if not full:
        press("Esc")
        return
    folder=out/"OutputParent"
    folder.mkdir(exist_ok=True)
    target=folder/"Delivery"/"clip.gif"
    press("Alt+N")
    time.sleep(.25)
    press("Ctrl+A")
    write(str(folder/"clip.gif"))
    time.sleep(.4)
    d.bae.shot("confirm")
    press("Enter")
    require(lambda:not d.bae.dialog(),"save dialog closed")
    d.settle()
    d.bae.shot("queued")
    button=max(d.rects("^Render$"),key=lambda r:r[0])
    assert button[0]>800,button
    d.hand.click(middle(button))
    def rendered():
        if target.is_file() and target.stat().st_size>30:
            try:
                with Image.open(target) as im:
                    return im.format,im.size,im.n_frames,im.convert("RGB").getpixel((80,48))
            except (OSError,ValueError,EOFError):
                return None
    data=until(rendered,35,None)
    checks.add(data and data[:3]==("GIF",(160,96),1) and data[3][0]>210 and data[3][2]<30 and not (folder/"clip.gif").exists(),
               "OutputParent/Delivery/clip.gif decoded: "+str(data))
    print("created",[(str(p.relative_to(folder)),p.stat().st_size) for p in folder.rglob("*") if p.is_file()],flush=True)
    d.settle()
    d.bae.shot("rendered")
    # Completed queue items are read-only. Render Again unlocks this item
    # without starting a second render or cloning its output module.
    d.hand.click(d.middle(r"^Done( \(with Warnings\))?$",which=-1),button="right")
    time.sleep(.65)
    native=[r for w in d.menus() for label,*r in d.inside(w) if label=="Render Again"]
    d.hand.click(middle(native[0]) if native else d.middle("^Render Again$"))
    d.settle()
    dlg,box,check,field,edit=select_folder(d,"Delivery")
    checks.add(checked(check) and edit.CurrentIsEnabled and value(edit)=="Delivery","reopen preserves name and checkbox")
    d.bae.shot("reopened")
    r=edit.CurrentBoundingRectangle
    field=(r.left,r.top,r.right,r.bottom)
    verify_left("reopened-folder",box,field)
    crop(out,"reopened-folder",box,field)
    press("Alt+D")
    time.sleep(.4)
    values=[value(e) for ty,n,r,e in controls(d,dlg) if ty==50004]
    print("reopened address edits",values,flush=True)
    checks.add(any(Path(v)==folder for v in values),"reopen in parent")
    press("Esc")
    time.sleep(.4)
    if d.bae.dialog():
        press("Esc")


def main():
    exe,root=(Path(a).resolve() for a in sys.argv[1:3])
    root.mkdir(exist_ok=True,parents=True)
    original=scale()
    checks=Results()
    try:
        for dpi,lang in [(100,"en"),(100,"zh"),(150,"en"),(150,"zh")]:
            if scale()!=dpi:
                scale(dpi)
                time.sleep(3)
            out=root/(lang+str(dpi))
            d=launch(exe,out,lang)
            try:
                print("desktop",lang,dpi,d.bae.scale(),flush=True)
                if "folder" in sys.argv:
                    subfolder(d,checks,lang,dpi)
                else:
                    break
            except Exception:
                traceback.print_exc()
                checks.add(False,"window "+lang+str(dpi))
                d.bae.shot("failed")
                if not d.bae.dialog():
                    print("names", [row[0][:75] for row in d.panels.read() if " · " in row[0]][:25], flush=True)
            finally:
                d.bae.process.kill()
                d.bae.process.wait(timeout=20)
                d.bae.log.close()
    finally:
        if scale()!=original:
            scale(original)
    print("RESULT failed:",checks.failed,flush=True)
    sys.exit(1 if checks.failed else 0)


if __name__=="__main__":
    main()
