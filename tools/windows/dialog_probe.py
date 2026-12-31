from seal_ui import *
out=Path('results').resolve()
d=Desktop(Path(sys.argv[1]).resolve(),out)
try:
    d.scene()
    if MAC:
        print(apple.osa(f"""tell application "System Events" to tell (first process whose unix id is {d.app.process.pid})
set size of window 1 to {{1000, 665}}
set position of window 1 to {{8, 102}}
return {{position of window 1, size of window 1}}
end tell""", "AppleScript"))
        time.sleep(2)
        d.menu("Composition","Add to Render Queue")
    else:
        d.key("Ctrl+M")
    time.sleep(1)
    if MAC:
        x,y=mid(d.box("Resize Panels · Project / Render Queue"))
        d.drag((x,y),(x,y-144))
        time.sleep(1)
    d.shot("queue")
    def target(pattern, name, n=-1):
        hits=d.find(pattern)
        if hits:return mid(hits[n])
        rows=(out/'bae.txt').read_text(errors="replace").splitlines()
        items=[r for r in rows if 'TARGET ' in r and name in r]
        print('target',items[-2:])
        x,y=map(float,re.findall(r'[\d.]+',items[-1].split('[')[-1]))
        return round(x+8),round(y+127)
    def press_target(pattern,name):
        p=target(pattern,name)
        print(name,p)
        check(0<p[0]<1024 and 31<=p[1]<=704,'off work area')
        d.click(p)
    press_target(" · Output Module$"," · Output Module")
    d.shot("output")
    if d.find(r"^(H\.264|PNG Sequence)$"):
        d.tap(r"^(H\.264|PNG Sequence)$")
        d.tap("^Animated GIF$")
    d.shot("format")
    print("buttons",d.find("^OK$"),d.find("^Cancel$"))
    press_target("^OK$","OK")
    d.shot("confirmed")
    check(not d.find("^Cancel$"),"OK did not close")
    press_target(" · Output Module$"," · Output Module")
    press_target("^Cancel$","Cancel")
    check(not d.find("^Cancel$"),"Cancel did not close")
finally:
    if d.app and d.app.process.poll() is None: d.shot("last")
    d.stop()
    print(sorted(set(line for line in (out/'bae.txt').read_text(errors='replace').splitlines() if 'WORK client=' in line or 'TARGET ' in line))[-15:])
