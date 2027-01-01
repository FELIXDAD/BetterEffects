"""Capture the Chinese About page on an isolated Windows runner."""
from pathlib import Path
import json, os, re, sys, tempfile, time
from PIL import ImageGrab
from seal_ui import Desktop, wait
from seal_menus import Native
from seal_dialogs import click_menu

assert sys.platform=="win32" and os.environ.get("GITHUB_ACTIONS")=="true"
base=Path.cwd()
exe=Path(sys.argv[1]).resolve(strict=True)
assert os.environ["BAE_BUILD_SHA"].encode() in exe.read_bytes()
out=base/"about"
out.mkdir()
def capture(name):
    w.d.hand.put(15,1000)
    time.sleep(1.2)
    ImageGrab.grab().save(out/(name+"-screen.png"))
    rows=w.rows()
    (out/(name+".json")).write_text(json.dumps(rows,ensure_ascii=False),encoding="utf-8")
    rects=[(x,y,r,b) for label,x,y,r,b in rows if "首选项" in label and r-x>520 and b-y>350]
    if rects:
        x,y,r,b=rects[0]
        ImageGrab.grab(bbox=(x-12,y-12,r+12,b+12)).save(out/(name+".png"))
    return rows

with tempfile.TemporaryDirectory() as t:
    home=Path(t)
    (home/"user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(home/"user"),SEAL_LANG="zh",BAE_LANG="zh")
    w=Desktop(exe,out)
    try:
        w.open()
        n=Native(w,None)
        menus=n.rows(n.u.GetMenu(n.win))
        print("Menu bar",[(r.title,r.enabled) for r in menus])
        help_menu,=[r for r in menus if "帮助" in r.title]
        choices=n.rows(help_menu.child)
        print("Help",[(r.title,r.enabled) for r in choices])
        about,=[r for r in choices if "关于" in r.title and "BAE" in r.title]
        click_menu(w,help_menu.title+"/"+about.title)
        time.sleep(2)
        capture("top")
        for i in range(5):
            w.d.hand.wheel((1090,530),-5)
            time.sleep(.65)
        rows=capture("groups")
        found=[(name,y) for name,x,y,r,b in rows if "619894043" in name or "1141870662" in name]
        print("Group rows",found)
        assert not any("加入 QQ 群" in r.title and r.enabled for r in choices)
        assert len(found)==2 and "619894043" in sorted(found,key=lambda row:row[1])[0][0]
        assert len(w.find("^复制群号$"))==2 and len(w.find("^加入$"))==2
        w.key("Esc")
    except Exception:
        if w.app: capture("failure")
        raise
    finally:
        w.stop()
