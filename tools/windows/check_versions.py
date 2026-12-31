"""Use two synthetic AE installations and their local settings, on an empty hosted runner."""
import os
import sys
import time
import re
from pathlib import Path
from bae_window import Bae, until
from use_mouse import Mouse

out = Path("versions").resolve()
out.mkdir(exist_ok=True)
os.environ["BAE_LANG"] = "zh"
os.environ["ProgramFiles"] = str(Path("ae-apps").resolve())
root = Path(os.environ["APPDATA"])/"Adobe"/"After Effects"

def props(**kwargs):
    return '<prop.list>' + ''.join(f'<prop.pair><key>{key}</key>{v}</prop.pair>' for key, v in kwargs.items()) + '</prop.list>'
for version, lang, name, age in [("26.2","设置","North",7200),("25.6","Prefs","South",60)]:
    folder = root/version
    folder.mkdir(parents=True, exist_ok=False)
    made = folder/"ModifiedWorkspaces"
    made.mkdir()
    frame = props(Frame=props(TabIDs="<array><string>AE Project</string><string>AE Composition</string></array>",Vis="<true/>"))
    xml = props(**{"UserName": f"<ustring>{name}</ustring>", "TopLevelFrame-0": frame})
    (made/"UserWorkspace_1.xml").write_text("<prop.map>"+xml+"</prop.map>",encoding="utf-8")
    main = folder/f"Adobe After Effects {version} {lang}.txt"
    value = '01' if version.startswith('25') else '00'
    main.write_bytes(f'["Main Pref Section v2"]\r\t"Pref_TOOL_TIPS" = {value}\r'.encode())
    os.utime(main, (time.time()-age,)*2)
b = Bae(str(Path(sys.argv[1]).resolve()), str(out), {
    "startup_repair.enable_home_screen": True,
    "memory_cpu.performance_level_asked": True,
    "previews.cache_frames_when_idle": False,
})
def log():
    return (out/"bae.txt").read_text(encoding="utf-8",errors="replace")
try:
    assert until(b.endpoint, 90, "endpoint")
    b.front()
    b.prepared(180)
    b.front()
    d = Mouse(b, str(out/"unused.png"))
    def see(pattern):
        return until(lambda: d.rects(pattern), 20, pattern)
    def click(pattern):
        assert see(pattern)
        d.hand.click(d.middle(pattern))
    home = "After Effects.*2025.*2026"
    older = "After Effects 2025 .*25.6"
    newer = "After Effects 2026 .*26.2"
    assert see(home)
    time.sleep(0.7)
    b.shot("home")
    click(home)
    assert see(older) and see("South")
    click(older)
    assert see(newer)
    time.sleep(0.7)
    b.shot("versions")
    click(newer)
    assert see("North") and not d.rects("South")
    time.sleep(0.7)
    b.shot("switched")
    click(newer)
    click(older)
    assert see("South") and not d.rects("North")
    assert until(lambda: "AE plug-ins:" in log(), 240, "initial scan")
    print([x[-110:] for x in log().splitlines() if "AE plug-ins:" in x],flush=True)
    assert see("^(导入|Import)$")
    d.hand.go(d.middle("^(导入|Import)$"))
    d.hand.press()
    start=time.perf_counter()
    d.hand.release()
    end=0
    done=0
    while not (end and done) and time.perf_counter() - start < 300:
        if not end and "searched the folders again" in log():
            end=time.perf_counter()
        if not done and d.rects("^(完成|Done)$"):
            done=time.perf_counter()
            print("Ready to dismiss (s)", done-start,flush=True)
            click("^(完成|Done)$")
        time.sleep(0.02)
    print("Release to scan completed (s)",end-start,flush=True)
    print([x[-155:] for x in log().splitlines() if "searched the folders again" in x],flush=True)
    assert end and done
    assert "25.6" in (Path(b.home)/"config/preferences.json").read_text(encoding="utf-8")
    assert "AE plug-ins: 250 effects" in log()
    assert "found: 249" in log()
except BaseException:
    b.shot("failed")
    print([x[-175:] for x in log().splitlines() if "AE plug-ins:" in x or "searched the folders again" in x or "ERROR" in x][:8],flush=True)
    raise
finally:
    b.process.kill()
    b.process.wait()
