"""Inspect an installed copy and wait for its own main window in a CI desktop."""
import json
import os
from pathlib import Path
import platform
import re
import subprocess as sp
import sys
import tempfile
import time

assert os.environ.get("GITHUB_ACTIONS")=="true"
base=Path(os.environ["RUNNER_TEMP"])/"signed-page"
base.mkdir(parents=True,exist_ok=True)
app=base/"BAE.app"
dmg,=Path(sys.argv[1]).rglob("*.dmg")
with tempfile.TemporaryDirectory() as mount:
    sp.run(["hdiutil","attach","-quiet","-readonly","-nobrowse","-noautoopen","-mountpoint",mount,dmg],check=True)
    try:
        sp.run(["ditto",Path(mount)/"BAE.app",app],check=True)
    finally:
        sp.run(["hdiutil","detach","-quiet",mount],check=True)
print("system",platform.mac_ver()[0],platform.machine(),flush=True)
assert platform.machine()=="arm64"
sp.run(["codesign","--verify","--strict","--deep","--verbose=2",app],check=True)
for path in sorted((app/"Contents/MacOS").iterdir()):
    sp.run(["codesign","--verify","--strict","--verbose=2",path],check=True)
    note=sp.check_output(["codesign","--display","--verbose=5",path],stderr=sp.STDOUT,text=True)
    assert "Page size=16384" in note, note
    fields=sp.check_output(["otool","-l",path],text=True)
    offset,length=map(int,re.search(r"cmd LC_CODE_SIGNATURE\s+cmdsize \d+\s+dataoff (\d+)\s+datasize (\d+)",fields).groups())
    assert offset+length==path.stat().st_size
    print("signed",path.name,"page 16384, file bytes",path.stat().st_size,"body",offset,"signature",length,flush=True)
program=app/"Contents/MacOS/bae"
home=base/"user"
prefs=base/"settings"
(home/"Documents").mkdir(parents=True)
(prefs/"config").mkdir(parents=True)
(prefs/"config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"startup_repair.enable_home_screen":False}}))
env={**os.environ,"HOME":str(home),"BAE_HOME":str(prefs)}
sp.run([program,"--headless","--smoke-test","30"],env=env,check=True,timeout=100)
window="""
ObjC.import("CoreGraphics");
const list = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1,0)));
JSON.stringify(list.filter(w => w.kCGWindowOwnerPID===PID_HERE && w.kCGWindowLayer===0 && w.kCGWindowBounds.Width>500).map(w=>w.kCGWindowBounds));
"""
with open("out/gui.log","wb") as log:
    proc=sp.Popen([program,"--log","info"],env=env,stdout=log,stderr=log)
    try:
        end=time.monotonic()+120
        while time.monotonic()<end:
            assert proc.poll() is None, "early GUI exit"
            bounds=json.loads(sp.check_output(["osascript","-l","JavaScript","-e",window.replace("PID_HERE",str(proc.pid))],text=True))
            if bounds and any(prefs.rglob("mcp-endpoint.json")):
                print("GUI running with main window",bounds,flush=True)
                time.sleep(3)
                assert proc.poll() is None
                sp.run(["screencapture","-x","out/open.png"],check=True)
                break
            time.sleep(1)
        else:
            raise TimeoutError("no main window and endpoint")
    finally:
        if proc.poll() is None:
            quit_js=f'ObjC.import("AppKit"); $.NSRunningApplication.runningApplicationWithProcessIdentifier({proc.pid}).terminate'
            sp.run(["osascript","-l","JavaScript","-e",quit_js])
            try:
                proc.wait(timeout=45)
            except sp.TimeoutExpired:
                proc.terminate()
                proc.wait(timeout=15)
                raise
assert proc.returncode==0, proc.returncode
print("RESULT ok verified bundle and both executables, smoke test, main window, clean exit")
