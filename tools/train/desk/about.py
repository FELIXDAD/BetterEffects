from seal_package import *
from windows_util import *
out=base/'evidence/about'
out.mkdir()
os.environ.update(SEAL_LANG="zh",BAE_LANG="zh")
app=Desktop(package(17),base/"about",lang="zh-CN")
try:
    p,h=app.p,app.h
    labels=app.labels()
    time.sleep(2)
    bar=list(menu(p,h))
    help_menu,=[m for m in bar if "帮助" in m["label"]]
    choices=list(menu(p,h,help_menu["child"]))
    item,=[m for m in choices if "关于" in m["label"] and "BAE" in m["label"]]
    assert 0<item['id']<65536 and not any("加入 QQ 群" in m['label'] for m in choices)
    post(p,h,0x111,item["id"])
    time.sleep(2)
    rows=accessible(p,h)
    region=rect(h)
    scale=U.GetDpiForWindow(W.HWND(h))/96
    def capture(name):
        good=snapshot(p,h,out/(name+".png"))
        (out/(name+".json")).write_text(json.dumps({"scale":scale,"region":region,"rows":rows,"capture":good},ensure_ascii=False),encoding="utf-8")
        print(name,round(scale,2),region,"PrintWindow",good,len(rows))
        return good
    shot=capture("about")
    cards=lambda:sorted(r[1:] for r in rows if "用 QQ 扫这个码" in r[0])
    content=[r[1:] for r in rows if "首选项" in r[0] and r[3]-r[1]>520 and r[4]-r[2]>350]
    if content and (len(cards())!=2 or cards()[-1][-1]>content[0][-1]-10):
        left,top,right,bottom=map(int,content[0])
        x,y=(left+right)//2,(top+bottom)//2
        assert region[0]<=x<region[2] and region[1]<=y<region[3]
        for _ in range(4):
            post(p,h,0x020A,((-600)&65535)<<16,((y&65535)<<16)|(x&65535))
            time.sleep(.5)
        rows=accessible(p,h)
        shot=capture("about-scrolled") and shot
    items=sorted((x,y,s) for s,x,y,r,b in rows if "619894043" in s or "1141870662" in s)
    print("ORDER",items,"QR",cards())
    assert len(items)==2 and "619894043" in items[0][2] and abs(items[0][1]-items[1][1])<=1
    for s in ["加入","复制"]:assert len([r for r in rows if r[0]==s])==2
    project=sorted(row[1:] for row in rows if row[0] in ("GitHub 仓库","视频介绍"))
    assert len(project)==len(cards())==2
    for (x,y,r,b),prev in zip(cards(),project):
        assert abs((x-prev[0])/scale-2)<=1.1 and abs((r-x)/scale-112)<=1 and abs((b-y)/scale-112)<=1
    assert shot,"Window not capturable on the private desktop"
finally:
    app.close()
