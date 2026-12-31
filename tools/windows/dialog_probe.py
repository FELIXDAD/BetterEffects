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
    d.shot("queue")
    d.tap(" · Output Module$")
    d.shot("output")
    d.tap(r"^(H\.264|PNG Sequence)$")
    d.tap("^Animated GIF$")
    d.shot("format")
    print("OK",d.box("^OK$",-1),"Cancel",d.box("^Cancel$",-1))
    d.tap("^OK$",-1)
    d.shot("confirmed")
    check(not d.find("^Cancel$"),"OK did not close")
    d.tap(" · Output Module$")
    d.tap("^Cancel$",-1)
    check(not d.find("^Cancel$"),"Cancel did not close")
finally:
    if d.app and d.app.process.poll() is None: d.shot("last")
    d.stop()
    print(sorted(set(line for line in (out/'bae.txt').read_text(errors='replace').splitlines() if 'WORK client=' in line))[-15:])
