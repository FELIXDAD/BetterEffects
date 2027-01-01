"""Keep the same Chinese and Latin text and the same desktop for both packages."""
import json, os, sys, tempfile, time
from pathlib import Path
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="win32"
from seal_package import unpack, earlier, OLD
from seal_ui import Desktop
from seal_dialogs import area
from change_scale import scale
from PIL import ImageGrab
from seal_dialogs import click_menu
from seal_menus import Native
base=Path.cwd()/"proof"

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

def check(exe,theme,zoom):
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
        for s in ("开源、免费的动画和合成软件。","直接打开你的 .aep","GitHub 下载页","rimlight.studio 下载页"):
            assert any(s in text for text in labels),s
        assert not any("替代品" in t for t in labels)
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


def show(exe,version,zoom):
    out=Path.cwd()/"proof"/(version+"-"+str(zoom))
    out.mkdir()
    ui=Desktop(exe,out)
    try:
        ui.scene(name="合成 BAE 对齐 017")
        rect,actual=area(ui)
        print(version,actual)
        assert actual[2]==zoom
        ui.shot("workspace")
        ui.key("Ctrl+K")
        ok=ui.box("^确定$")
        cancel=ui.box("^取消$")
        ui.shot("buttons")
        rows=ui.rows()
        (out/"labels.json").write_text(json.dumps(rows,ensure_ascii=False),encoding="utf-8")
        print("buttons",ok,cancel)
        ui.key("Esc")
        assert not ui.find("^确定$")
    finally:
        ui.stop()

with tempfile.TemporaryDirectory() as work:
    root=Path(work)
    (root/"user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(root/"user"),SEAL_LANG="zh")
    old=earlier(root)
    file,=(Path.cwd()/"package").rglob("BAE-0.2.17-"+OLD[0])
    new=unpack(file,root/"new")
    assert os.environ["BAE_BUILD_SHA"].encode() in new.read_bytes()
    orig=scale()
    try:
        for zoom in (100,150):
            if scale()!=zoom:
                scale(zoom)
                time.sleep(3)
            for version,exe in (("0.2.16",old),("0.2.17",new)):
                show(exe,version,zoom)
            for theme in ("darkest","light"):
                check(new,theme,zoom)
    finally:
        if scale()!=orig:scale(orig)
