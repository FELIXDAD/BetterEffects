"""Only on disposable Windows CI. Physical mouse and keyboard, state from the running app."""
import os, re, sys, json, subprocess, time, traceback
from pathlib import Path
from PIL import ImageGrab
from bae_window import Bae, U, C, W, until
from use_mouse import Mouse, press
from press_keys import Panels
from guides_and_axes import comp_named, result
from change_scale import scale

os.environ["BAE_NATIVE_FLOATING"] = "1"
ROOT=Path(sys.argv[3]).resolve()
ROOT.mkdir(exist_ok=True,parents=True)
new,old=map(os.path.abspath,sys.argv[1:3])
failed=[]
live=[]
SET={"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False}
def check(name, run):
    try:
        run()
        print("PASS",name,flush=True)
    except Exception:
        failed.append(name)
        traceback.print_exc()
        print("FAIL",name,flush=True)
        shot("failed-"+name)
        for d in live:
            try: dump(d,"failed-"+name)
            except Exception: pass

def shot(label):
    if label.endswith("-start") or label.startswith(("undock-","failed-")):return
    # Software presentation on the CI desktop can trail the property readback.
    time.sleep(11)
    ImageGrab.grab().save(ROOT/(label+".png"))

def dump(d,name):
    (ROOT/(name+".txt")).write_text("\n".join(map(str,d.panels.read())),encoding="utf-8")

def mid(r):
    return round((r[0]+r[2])/2), round((r[1]+r[3])/2)

def ready(exe,name,make):
    out=str(ROOT/name)
    b=Bae(exe,out,SET)
    assert until(b.endpoint,90,"endpoint")
    b.prepared()
    b.front()
    d=Mouse(b,os.path.join(out,"view.png"))
    live.append(d)
    d.focus_window=b.window
    out=d.script(make+'"made";')
    assert "made" in out,(name,out[:700])
    d.hand.frame=.24
    d.settle(2)
    d.panels.read()
    d.settle(2)
    return d

def close(d):
    d.bae.process.kill()
    d.bae.process.wait(20)
    live.remove(d)

def windows(d):
    found=[]
    def each(hwnd,_):
        p=W.DWORD()
        U.GetWindowThreadProcessId(hwnd,C.byref(p))
        if p.value==d.bae.process.pid and hwnd!=d.bae.window and U.IsWindowVisible(hwnd):
            r=W.RECT()
            U.GetWindowRect(hwnd,C.byref(r))
            if r.right-r.left>220 and r.bottom-r.top>130:
                found.append(hwnd)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(each),0)
    return found

def front(hwnd):
    if U.GetForegroundWindow()!=hwnd:
        U.SetForegroundWindow(hwnd)
        time.sleep(.25)
    if U.GetForegroundWindow()!=hwnd:
        press("Alt")
        U.SetForegroundWindow(hwnd)
    assert until(lambda:U.GetForegroundWindow()==hwnd,5,"foreground")

def helper():
    # Separate process so the BAE window must really regain focus on mouse-down.
    p=subprocess.Popen([sys.executable,"-c",'import ctypes as c; c.windll.user32.MessageBoxW(None,"Switch back to the timeline","Focus check",0)'])
    U.FindWindowW.restype=W.HWND
    U.FindWindowW.argtypes=[W.LPCWSTR,W.LPCWSTR]
    U.SetWindowPos.argtypes=[W.HWND,W.HWND,C.c_int,C.c_int,C.c_int,C.c_int,W.UINT]
    U.GetForegroundWindow.restype=W.HWND
    box=until(lambda:U.FindWindowW(None,"Focus check"),20,"other window")
    assert box and U.SetWindowPos(box,-1,1620,80,265,105,0x0040)
    return p,box

def slow(d):
    for _ in range(3): d.selection()
    time.sleep(.23)

def stroke(d,a,b,label,away=False,cross=False):
    d.hand.click((1740,90))
    until(lambda:U.GetForegroundWindow()==outside,5,"other process focused")
    slow(d)
    d.hand.go(a)
    assert U.GetForegroundWindow()==outside
    before=U.GetForegroundWindow()
    d.hand.press()
    try:
        slow(d)
        if label=="root-whip-first":shot("root-whip-press")
        dx,dy=b[0]-a[0],b[1]-a[1]
        f=min(.25,8/max(abs(dx),abs(dy),1))
        d.hand.go((a[0]+dx*f,a[1]+dy*f),4)
        slow(d)
        after=U.GetForegroundWindow()
        print("activation",label,"from",before,"to",after,"expected",d.focus_window,"at",a,b,flush=True)
        assert after==d.focus_window,"first press did not activate target"
        if cross:
            d.hand.go((1150,335))
            slow(d)
            shot(label+"-cross")
            im=ImageGrab.grab().convert("RGB")
            def line_pixel(y):
                x=round(1150+(a[0]-1150)*(y-335)/(a[1]-335))
                return any(blue-red>65 and blue-green>30 for red,green,blue in (im.getpixel((x+i,y)) for i in range(-6,7)))
            count=sum(line_pixel(y) for y in range(345,455))
            for _ in range(15):
                if count>=95:break
                time.sleep(1)
                im=ImageGrab.grab().convert("RGB")
                count=sum(line_pixel(y) for y in range(345,455))
            im.save(ROOT/(label+"-cross.png"))
            print("Cross window blue line, rows of 110:",count,flush=True)
            if count<95:failed.append("cross-window guide")
        d.hand.go(b)
        slow(d)
        shot(label+"-hold")
        if away:
            front(outside)
            slow(d)
            assert U.GetForegroundWindow()==outside
    finally:
        d.hand.release()
    time.sleep(.25)
    if away: front(d.focus_window)
    d.hand.go((1530,275))
    d.settle(2)
    shot(label+"-after")

def undock(d,which,at):
    front(d.focus_window)
    d.hand.click(d.tab(which),button="right")
    d.settle(2)
    shot("undock-"+which)
    d.hand.click(d.middle("^Undock Panel$"))
    win=until(lambda:windows(d),20,"native panel")[0]
    time.sleep(.7)
    U.SetWindowPos(win,0,*at,0x0040)
    d.focus_window=win
    front(win)
    d.panels=Panels(win)
    d.panels.read()
    d.settle(2)
    dump(d,"float-"+which)
    shot("float-"+which)
def centre(rect):
    """Find the grey card by its long rows, independently of gizmo size."""
    im = ImageGrab.grab(rect).convert("RGB")
    rows = []
    for y in range(im.height):
        xs = []
        for x in range(im.width):
            r, g, b = im.getpixel((x, y))
            if 105 <= r <= 145 and abs(g - r) <= 1 and abs(b - r) <= 1:
                xs.append(x)
        if len(xs) > 250 and 345 <= xs[-1] - xs[0] <= 370:
            rows.append(((xs[0] + xs[-1] + 1) // 2, y))
    if len(rows) < 200:
        return None
    # The dotted outline can move the grey bounding box by a pixel.
    # Refine it using the symmetric blue end cap in the front view.
    cx = rows[len(rows) // 2][0]
    cy = (rows[0][1] + rows[-1][1] + 1) // 2
    tip = []
    for y in range(cy - 10, cy + 10):
        for x in range(cx - 10, cx + 10):
            r, g, b = im.getpixel((x, y))
            if b > 190 and b - max(r, g) > 55:
                tip.append((x, y))
    if not tip:
        return rect[0]+cx, rect[1]+cy
    xs, ys = zip(*tip)
    return (rect[0] + (min(xs) + max(xs) + 1) // 2,
            rect[1] + (min(ys) + max(ys) + 1) // 2)


MAKE='''var c=app.project.items.addComp("KEYS",800,600,1,8,25);
var a=c.layers.addSolid([0.48,0.48,0.48],"Card",360,240,1);
var k=c.layers.addSolid([0.23,0.3,0.8],"Ink",48,48,1);
var t=k.property("ADBE Transform Group");
var r=t.property("ADBE Rotate Z"),o=t.property("ADBE Opacity");
r.setValueAtTime(1,70);r.setValueAtTime(3,95);
o.setValueAtTime(2,80);
c.openInViewer();a.selected=false;k.selected=true;'''
READ=comp_named("KEYS")+'''var k=g.layer("Ink"), t=k.property("ADBE Transform Group"), r=t.property("ADBE Rotate Z"),o=t.property("ADBE Opacity");'''

def row(d,pattern):
    return d.rect("“Ink” .*"+pattern+"$")

def ink(d,kind):
    if kind=="marquee":
        return str(result(d,READ+"r.selectedKeys.join(',')+'!';"))
    return str(result(d,READ+{"whip":"o.expression+'!';","bar":"k.startTime.toFixed(3);","key":"r.keyTime(1).toFixed(3);"}[kind]))

def points(d,kind):
    if kind=="bar":
        a=mid(d.bar("Ink"))
        return a,(a[0]+74,a[1])
    if kind=="whip":
        return mid(row(d,"Opacity · Property Pick Whip")),mid(row(d,"Rotation"))
    keys=d.rects("“Ink” .*Rotation · Keyframe")
    assert len(keys)==2,keys
    left,right=sorted(map(mid,keys))
    if kind=="key":return left,(left[0]+55,left[1])
    return (left[0]-28,left[1]-5),(right[0]+25,right[1]+4)

def timeline_case(d,kind,tag,away):
    front(d.focus_window)
    d.hand.click(d.layer("Ink"))
    d.settle(1)
    if not d.rects("“Ink” .*Rotation · Keyframe"):
        press("U")
        d.settle(2)
    dump(d,tag+"-keys")
    a,b=points(d,kind)
    before=ink(d,kind)
    name=tag+"-"+kind+("-cancel" if away else "-first")
    stroke(d,a,b,name,away,kind=="whip" and tag=="float" and not away)
    after=ink(d,kind)
    print("READ",name,before,after,flush=True)
    if away:
        assert after==before,(kind,before,after)
        return
    if kind=="marquee":
        assert after=="1,2!" and before!=after,(before,after)
        return
    if kind=="whip":
        assert "rotation" in after.lower() and before!=after,(before,after)
    else:
        assert float(after)>float(before),(before,after)
    press("Ctrl+Z")
    d.settle(2)
    undo=ink(d,kind)
    print("UNDO",name,undo,flush=True)
    assert undo==before,(before,undo)

def timeline():
    d=ready(new,"motion",MAKE)
    try:
        for tag in ["root","float"]:
            if tag=="float": undock(d,"timeline",(80,485,1480,470))
            dump(d,tag+"-start")
            shot(tag+"-start")
            for kind in ["whip","bar","key","marquee"]:
                check(tag+"-"+kind,lambda:timeline_case(d,kind,tag,False))
            if tag=="float":
                for kind in ["whip"]:
                    check(tag+"-cancel-"+kind,lambda:timeline_case(d,kind,tag,True))
    finally:close(d)

def gizmo():
    d=ready(new,"gizmo",'''var g=app.project.items.addComp("KEYS",800,600,1,6,25);
    var a=g.layers.addSolid([.48,.48,.48],"Card",360,240,1);a.threeDLayer=true;g.openInViewer();a.selected=true;''')
    try:
        d.hand.click(d.tab("composition"))
        press("/")
        d.settle(3)
        def xval():return float(result(d,comp_named("KEYS")+'g.layer("Card").property("ADBE Transform Group").property("ADBE Position").value[0].toFixed(3);'))
        for label in ["root","float"]:
            if label=="float":undock(d,"composition",(210,120,1250,800))
            rect=max(d.rects("^Composition$"),key=lambda a:(a[2]-a[0])*(a[3]-a[1]))
            d.hand.go((75,500))
            d.settle(2)
            x,y=until(lambda:centre(rect),15,"360x240 grey layer")
            for away in [False]:
                before=xval()
                stroke(d,(x+108,y),(x+153,y),label+"-gizmo-"+("cancel" if away else "first"),away)
                after=xval()
                print("GIZMO",label,away,before,after,flush=True)
                if away:assert before==after
                else:
                    assert abs(after-before-45)<2
                    press("Ctrl+Z")
                    d.settle(2)
                    assert xval()==before
    finally:close(d)
STYLES='''var c=app.project.items.addComp("KEYS",420,260,1,6,25);
var a=c.layers.addSolid([.6,.6,.6],"Slate",180,120,1);c.openInViewer();a.selected=true;
var s=a.property("ADBE Layer Styles").property("dropShadow/enabled");'''
STYLE_READ=comp_named("KEYS")+'''var a=g.layer("Slate"),s=a.property("ADBE Layer Styles").property("dropShadow/enabled");
[s.enabled,s.property("dropShadow/distance").value,g.numLayers].join(":");'''
def sty(d):
    return str(result(d,STYLE_READ))
def styles():
    U.RegisterClipboardFormatW.argtypes=[W.LPCWSTR]
    fmt=U.RegisterClipboardFormatW("org.bettereffects.layer-styles.v1")
    a=ready(new,"style-source",STYLES+'''s.enabled=true;s.property("dropShadow/distance").setValue(19);''')
    try:
        print("SOURCE",sty(a))
        a.hand.click(a.layer("Slate"))
        a.settle(2)
        group="“Slate” · Layer Styles · Select$"
        if not a.rects(group):
            a.hand.click(a.middle("“Slate” · Expand$"))
            a.settle(3)
        dump(a,"source-rows")
        press("Ctrl+C")
        a.settle(2)
        a.hand.click(a.middle(group))
        a.settle(2)
        shot("styles-01-source")
        serial=U.GetClipboardSequenceNumber()
        press("Ctrl+C")
        slow(a)
        now=U.GetClipboardSequenceNumber()
        print("COPY",serial,now,U.IsClipboardFormatAvailable(fmt))
        assert U.IsClipboardFormatAvailable(fmt) and serial!=now,"new app did not publish style"
        press("Ctrl+V")
        a.settle(3)
        print("PASTE in source after previous whole-layer copy",sty(a))
        assert sty(a)=="true:19:1"
        for other,suffix in [(new,"new")]:
            def paste():
                b=ready(other,"target-"+suffix,STYLES)
                try:
                    assert b.bae.process.pid!=a.bae.process.pid
                    b.hand.click(b.layer("Slate"))
                    b.settle(2)
                    before=sty(b)
                    print("PASTE",suffix,"pids",a.bae.process.pid,b.bae.process.pid,"before",before,"format",U.IsClipboardFormatAvailable(fmt))
                    assert U.IsClipboardFormatAvailable(fmt)
                    assert before.startswith("false:")
                    press("Ctrl+V")
                    b.settle(3)
                    shot("styles-02-"+suffix)
                    after=sty(b)
                    print("PASTE",suffix,"after",after,"running",b.bae.process.poll() is None)
                    assert b.bae.process.poll() is None
                    if suffix=="015":
                        assert after==before
                        press("P")
                        b.settle(2)
                        assert b.rects("“Slate” .*Position$"),"old build stopped taking shortcuts"
                        shot("styles-03-015-alive")
                    else:
                        assert after=="true:19:1",(after,before)
                        if b.rects("“Slate” · Expand$"):b.hand.click(b.middle("“Slate” · Expand$"))
                        b.settle(2)
                        assert b.rects(group)
                        b.hand.click(b.middle("“Slate” · Layer Styles$"))
                        b.settle(3)
                        dump(b,"expanded")
                        shadow="“Slate” .*Drop Shadow$"
                        if b.rects(shadow):
                            b.hand.click(b.middle(shadow))
                            b.settle(3)
                        dump(b,"parameters")
                        shot("styles-03-new-expanded")
                        press("Ctrl+Z")
                        b.settle(2)
                        print("UNDO style",sty(b))
                        assert sty(b)==before
                finally:close(b)
            check("paste-"+suffix,paste)
    finally:close(a)

def matte():
    d=ready(new,"matte",'''var g=app.project.items.addComp("KEYS",480,300,1,8,25);
    for(var i=1;i<=11;i++){var a=g.layers.addShape();a.name="Mask"+i;}
    g.openInViewer();
    for(var i=1;i<=11;i++)g.layer(i).selected=true;''')
    try:
        d.hand.click(d.tab("timeline"))
        d.settle(2)
        if not d.rects("“Mask10” · Track Matte Pick Whip$"):
            press("F4")
            d.settle(3)
        dump(d,"matte-rows")
        print("SELECTED",d.selection()[:1200])
        def count():
            return result(d,comp_named("KEYS")+'''var n=0;
            for(var i=2;i<=11;i++) if(g.layer(i).trackMatteLayer && g.layer(i).trackMatteLayer.index==1)n++;
            [n,g.layer(1).enabled,g.layer(1).hasTrackMatte].join(":");''')
        source=d.middle("“Mask10” · Track Matte Pick Whip$")
        target=d.layer("Mask11")
        d.hand.drag(source,target,hold=.9)
        d.settle(3)
        d.hand.go((1210,630))
        shot("matte-linked")
        read=count()
        print("MATTE",read)
        assert read=="10:false:false",read
        press("Ctrl+Z")
        d.settle(2)
        assert count()=="0:true:false"
        shot("matte-undo")
        d.hand.click(d.middle("“Mask10” · Track Matte$"))
        time.sleep(1.2)
        shot("matte-choice")
        dump(d,"matte-choice")
        d.hand.click(d.middle("^1[.] Mask11$"))
        d.settle(3)
        shot("matte-dropdown")
        read=count()
        print("DROPDOWN",read)
        assert read=="10:false:false",read
        press("Ctrl+Z")
        d.settle(2)
        assert count()=="0:true:false"
    finally:close(d)

def folders():
    d=ready(new,"folders",'''var g=app.project.items.addComp("KEYS",480,300,1,8,25);g.openInViewer();
    var a=app.project.items.addFolder("First"),b=app.project.items.addFolder("Second");
    var p=app.project.items.addFolder("Bucket"),t=app.project.items.addFolder("Child");t.parentFolder=a;''')
    try:
        if not d.rects("^First$") and d.rects("^Project$"):
            d.hand.click(d.middle("^Project$"))
            d.settle(2)
        dump(d,"folder-rows")
        def read():
            return result(d,'''var s=[];for(var i=1;i<=app.project.numItems;i++){
            var o=app.project.item(i);s.push(o.name+"-"+o.parentFolder.name)}s.sort().join(",");''')
        before=read()
        d.hand.click(d.row("First"))
        d.hand.click(d.row("Second"),keys=("Ctrl",))
        if d.rects("^Child$",(0,262,320,690)):d.hand.click(d.row("Child"),keys=("Ctrl",))
        d.settle(2)
        shot("folders-01-select")
        d.hand.drag(d.row("First"),d.row("Bucket"),hold=.8)
        d.settle(2)
        after=read()
        print("FOLDERS",before,after)
        d.hand.go((710,700))
        shot("folders-02-drop")
        assert all(t in after for t in ("First-Bucket","Second-Bucket","Child-First")),after
        press("Ctrl+Z")
        d.settle(2)
        assert read()==before
        d.hand.click(d.row("First"))
        d.hand.click(d.row("Second"),keys=("Ctrl",))
        d.settle(2)
        d.hand.click(d.middle("^New Folder$"))
        d.settle(2)
        shot("folders-03-create")
        press("Enter")
        d.settle(2)
        created=read()
        print("NEW EMPTY",created)
        assert all(i in created for i in before.split(",")) and "Untitled" in created
        assert "Untitled 1-First" not in created
    finally:close(d)
def menus():
    old_dpi=scale()
    try:
        for pct in [125,150]:
            scale(pct)
            time.sleep(2)
            d=ready(new,"menu-"+str(pct),MAKE+'''
            var m=k.property("ADBE Effect Parade").addProperty("ADBE Dropdown Control").property(1);
            m.setPropertyParameters(["This is an unusually long dropdown menu entry","Next"]);
            m.setValueAtTime(1,1);m.setValueAtTime(2,2);k.selected=true;''')
            try:
                d.hand.click(d.layer("Ink"))
                press("U")
                d.settle(3)
                dump(d,"menu-"+str(pct))
                shot("menu-"+str(pct))
                print("Menu on",scale(),d.rects("“Ink” .*Menu · Property Pick Whip$"))
                assert d.rects("“Ink” .*Menu · Property Pick Whip$")
            finally:close(d)
    finally:scale(old_dpi)

def main():
    global outside
    p,outside=helper()
    try:
        for name,run in [("timeline",timeline),("gizmo",gizmo),("styles",styles),("matte",matte),("folders",folders),("menus",menus)]:
            if len(sys.argv)>4 and name not in sys.argv[4:]:continue
            check(name,run)
    finally:
        for d in live[:]: close(d)
        p.kill()
    print("FAILED",failed,flush=True)
    sys.exit(bool(failed))

if __name__=="__main__":main()
