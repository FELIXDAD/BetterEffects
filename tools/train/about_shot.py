"""Capture the two themed codes on a fresh Windows desktop at both DPI settings."""
from pathlib import Path
import json, os, sys, tempfile, time, traceback
from PIL import ImageGrab
from seal_ui import Desktop
from seal_menus import Native
from seal_dialogs import click_menu, area
from change_scale import scale

assert sys.platform=="win32" and os.environ.get("GITHUB_ACTIONS")=="true"
base=Path.cwd()/"about"
exe=Path(sys.argv[1]).resolve(strict=True)
assert os.environ["BAE_BUILD_SHA"].encode() in exe.read_bytes()
base.mkdir()
def capture(w, name):
    w.d.hand.put(15,1000)
    time.sleep(1.2)
    rows=w.rows()
    (base/(name+".json")).write_text(json.dumps(rows,ensure_ascii=False),encoding="utf-8")
    rects=[(x,y,r,b) for label,x,y,r,b in rows if "首选项" in label and r-x>520 and b-y>350]
    assert rects
    x,y,r,b=rects[0]
    screen=ImageGrab.grab()
    screen.save(base/(name+"-screen.png"))
    rect=(max(x-10,0),max(y-10,0),min(r+10,screen.width),min(b+10,screen.height))
    ImageGrab.grab(bbox=rect).save(base/(name+".png"))
    return rows,(x,y,r,b)

def check(theme,zoom):
    name=f"{theme}-{zoom}"
    out=base/name
    out.mkdir()
    w=Desktop(exe,out)
    try:
        w.open(theme=theme)
        print(name,area(w))
        assert area(w)[1][2]==zoom
        n=Native(w,None)
        menus=n.rows(n.u.GetMenu(n.win))
        help_menu,=[r for r in menus if "帮助" in r.title]
        choices=n.rows(help_menu.child)
        assert not any("加入 QQ 群" in r.title for r in choices)
        about,=[r for r in choices if "关于" in r.title and "BAE" in r.title]
        click_menu(w,help_menu.title+"/"+about.title)
        time.sleep(2)
        rows,rect=capture(w,name+"-top")
        labels=[r[0] for r in rows]
        print("Downloads", [s for s in labels if "下载页" in s])
        assert all(any(s in label for label in labels) for s in ("GitHub 下载页","rimlight.studio 下载页"))
        def codes():
            return sorted(row[1:] for row in rows if "用 QQ 扫这个码" in row[0])
        if len(codes())!=2 or max(r[3] for r in codes())>rect[3]-10:
            for i in range(4):
                w.d.hand.wheel((1050,530),-5)
                time.sleep(.65)
        rows,rect=capture(w,name)
        points=zoom/100
        print("Region",rect,"codes",codes())
        for s in ["加入","复制"]:
            assert len([r for r in rows if r[0]==s])==2,s
        group_numbers=sorted((x,y,s) for s,x,y,r,b in rows if "619894043" in s or "1141870662" in s)
        print("Group numbers",group_numbers)
        assert len(group_numbers)==2 and "619894043" in group_numbers[0][2]
        assert abs(group_numbers[0][1]-group_numbers[1][1])<=1
        project=sorted(row[1:] for row in rows if row[0] in ("GitHub 仓库","视频介绍"))
        assert len(codes())==len(project)==2
        for (x,y,r,b),prev in zip(codes(),project):
            assert abs((x-prev[0])/points-2)<=1.1,(x,prev[0])
            assert abs((r-x)/points-112)<=1 and abs((b-y)/points-112)<=1
            assert rect[1]<=y<b<=rect[3]
        w.key("Esc")
    except Exception:
        ImageGrab.grab().save(base/(name+"-failure.png"))
        raise
    finally:
        w.stop()

with tempfile.TemporaryDirectory() as t:
    home=Path(t)
    (home/"user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(home/"user"),SEAL_LANG="zh",BAE_LANG="zh")
    orig=scale()
    errors=[]
    try:
        for zoom in (100,150):
            if scale()!=zoom:
                scale(zoom)
                time.sleep(3)
            for theme in ("darkest","light"):
                try:
                    check(theme,zoom)
                except Exception:
                    traceback.print_exc()
                    errors.append((zoom,theme))
    finally:
        if scale()!=orig:scale(orig)
    assert not errors,errors
