"""Exercise the native Settings menu and audio hardware button on a hosted Mac."""
import json
import os
import plistlib
import shutil
import subprocess
import time
from pathlib import Path
from docked_panel import click, osa, ours, until

assert os.environ.get("GITHUB_ACTIONS") == "true"
out = Path("out").resolve()
app = out / "BAE.app" / "Contents"
home = out / "gaps-work" / "bae"
own = out / "gaps-work" / "home"
(app / "MacOS").mkdir(parents=True)
(own / "Documents").mkdir(parents=True)
(home / "config").mkdir(parents=True)
for exe in ["bae", "bae-aex-runner"]:
    shutil.copy2(Path("target/debug") / exe, app / "MacOS" / exe)
(app / "Info.plist").write_bytes(plistlib.dumps(dict(CFBundleName="BAE", CFBundleExecutable="bae",
                    CFBundlePackageType="APPL", CFBundleIdentifier="test.bae.audio")))
(home / "config/preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,
    "data":{"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False}}))
log = open(out / "bae.log", "wb")
bae = subprocess.Popen([app / "MacOS/bae", "--log", "info"], stdout=log, stderr=log,
                       env={**os.environ,"HOME":str(own),"BAE_HOME":str(home),"BAE_LANG":"en"})
ours.pid = bae.pid

def events(action):
    return osa(f'tell application "System Events" to tell (first process whose unix id is {ours.pid})\n{action}\nend tell', "AppleScript")

def shot(name):
    subprocess.run(["screencapture", "-x", str(out / (name + ".png"))], check=True)

def button():
    return events("""repeat with b in (entire contents of front window)
try
if role of b is "AXButton" then
if ((name of b as text) starts with "Settings") or ((description of b as text) starts with "Settings") then
set {xx, yy} to position of b
set {ww, hh} to size of b
return ((xx + ww div 2) as text) & " " & ((yy + hh div 2) as text)
end if
end if
end try
end repeat
return "" """)

try:
    time.sleep(20)
    assert until(lambda: events("return count windows") not in ("0",""), 60)
    events("set frontmost to true")
    time.sleep(2)
    ours()
    shot("before")
    print(events("return name of every menu bar item of menu bar 1"))
    print(events("return name of every menu item of menu 1 of menu bar item 2 of menu bar 1"))
    items = 'menu 1 of menu item "Settings" of menu 1 of menu bar item 2 of menu bar 1'
    print(events("return name of every menu item of " + items))
    print(events('click (first menu item of ' + items + ' whose name starts with "Audio")'))
    time.sleep(4)
    shot("preferences")
    center = button()
    if not center:
        source = out / "find.swift"
        source.write_text("""
import Foundation
import Vision
let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.usesLanguageCorrection = false
try VNImageRequestHandler(url: URL(fileURLWithPath: "out/preferences.png")).perform([request])
for region in request.results ?? [] {
    if let line = region.topCandidates(1).first?.string, line.hasPrefix("Settings") {
        print(region.boundingBox.midX, 1 - region.boundingBox.midY)
    }
}
""")
        pos = subprocess.check_output(["swift", source], text=True).strip().splitlines()
        print("OCR", pos)
        dims = osa('ObjC.import("AppKit");const f=$.NSScreen.mainScreen.frame.size; f.width+" "+f.height')
        assert len(pos)==1, pos
        center = " ".join(str(round(float(x)*int(w))) for x,w in zip(pos[0].split(),dims.split()))
    print("button",center)
    click(*map(int,center.split()))
    def audio():
        front = osa('ObjC.import("AppKit");$.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName.js')
        print("front",front)
        return front == "Audio MIDI Setup"
    ok = until(audio, 25, 2)
    time.sleep(1)
    shot("audio")
    assert ok
finally:
    bae.terminate()
