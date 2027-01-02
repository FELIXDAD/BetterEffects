"""Interleave three launches each on the same display and exercise the unmodified default workbench."""
from pathlib import Path
import tempfile, sys, os, datetime, statistics, re, json, time, subprocess
from statistics import median
windows = sys.platform == 'win32'
if windows:
    import ctypes as c
    u = c.windll.user32

def once(exe, home):
    home.mkdir()
    (home / "config").mkdir()
    (home / "user/Documents").mkdir(parents=True)
    (home / "config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"updates.check_automatically":False,"updates.install_automatically":False,"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False,"appearance.show_coachmarks":False,"appearance.language":"en"}}))
    env = dict(os.environ, HOME=str(home/"user"), BAE_HOME=str(home), NO_COLOR="1")
    log = home / "log"
    with log.open("wb") as fd:
        start = time.time()
        process = subprocess.Popen([exe,"--log","info,bae_frame=debug"],env=env,stdout=fd,stderr=fd)
    try:
        for i in range(600):
            if process.poll() is not None: raise RuntimeError("exited")
            text = log.read_text(encoding="utf-8", errors="replace")
            if "bae_frame" in text: break
            if i>=80 and "plugins loaded" in text: break
            time.sleep(.05)
        time.sleep(2.)
        off = log.stat().st_size
        if windows:
            pid = c.c_ulong()
            u.GetWindowThreadProcessId(u.GetForegroundWindow(), c.byref(pid))
            assert pid.value==process.pid
            for i in range(260):
                u.SetCursorPos(410+i%200,248+i%90)
                time.sleep(.017)
        else:
            subprocess.run(["osascript","-l","JavaScript","-e", '''ObjC.import("AppKit"); ObjC.import("CoreGraphics");
if ($.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != '''+str(process.pid)+''') throw Error("not in front");
for(let i=0;i<260;i++){ $.CGEventPost(0,$.CGEventCreateMouseEvent(null,5,{x:410+i%200,y:248+i%90},0)); delay(.017); }'''],check=True)
        time.sleep(.4)
    finally:
        if process.poll() is None: process.kill()
        process.wait(25)
    def clean(t): return re.sub(r"\x1b\[[0-9;]*m", "", t.decode("utf-8",errors="replace"))
    raw = log.read_bytes()
    text, drag = clean(raw), clean(raw[off:])
    if "bae_frame" not in text: print(text[-1100:],flush=True)
    def timestamp(name):
        m=re.search(r"(?m)^(\S+?Z)\s+\w+ .*?"+name,text)
        if not m: return 0
        return (datetime.datetime.fromisoformat(m[1].replace('Z','+00:00')).timestamp()-start)*1000
    samples = [float(x) for x in re.findall(r"bae_frame:.*?ui=([0-9.]+)",drag)]
    print("sample frame",next((x for x in drag.splitlines() if "bae_frame" in x),"none")[:190], flush=True)
    return dict(first_frame_ms=timestamp("bae_frame"), loaded_ms=timestamp("plugins loaded"), count=len(samples), median_ui_ms=median(samples) if samples else 0)

if __name__=="__main__":
    exe, old, dest=[Path(a).resolve() for a in sys.argv[1:]]
    values = {"before":[], "after":[]}
    with tempfile.TemporaryDirectory() as tmp:
        for i in range(3):
            order=list(values) if i!=1 else list(reversed(values))
            for key in order:
                row=once(old if key=="before" else exe,Path(tmp)/(key+str(i)))
                print(i,key,row,flush=True)
                values[key].append(row)
                dest.write_text(json.dumps(values,indent=2))
    for k in ("first_frame_ms","median_ui_ms"):
        a,b=(median(x[k] for x in group) for group in values.values())
        print(k,a,b,b/a if a else None,flush=True)
        assert a>0 and b>0
