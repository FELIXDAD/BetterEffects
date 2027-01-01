"""Inspect the real Windows workbench on the disposable hosted desktop."""
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import sys
import time

from PIL import ImageGrab
sys.path.insert(0,str(Path.cwd()/"tools/windows"))
from seal_014 import resolution
from seal_ui import Desktop, U, wait
from bae_window import Bae

assert os.environ["RUNNER_ENVIRONMENT"]=="github-hosted" and sys.platform=="win32"
base=Path(os.environ["RUNNER_TEMP"])
art=base/"bars"
art.mkdir()
exe=(Path.cwd()/"target/debug/bae.exe").resolve()
assert exe.is_file()
original = U.GetSystemMetrics(0), U.GetSystemMetrics(1)

def capture(lang, skin, scale):
    label = f"{skin}-{lang}-{scale}"
    os.environ.update(SEAL_LANG=lang, BAE_GPU_VALIDATION="0", BAE_LEVEL="high")
    d=Desktop(exe,base/label)
    settings=d.home/"config/preferences.json"
    os.environ["HOME"]=str(d.home)
    settings.write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{
        "appearance.language":"zh-CN" if lang=="zh" else "en",
        "appearance.skin":skin,"appearance.color_theme":"darkest",
        "appearance.interface_size":str(scale),
        "startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,
        "agent.mcp_endpoint":True,"updates.check_automatically":False,
        "updates.install_automatically":False,"previews.cache_frames_when_idle":False,
    }}),encoding="utf-8")
    try:
        d.app=Bae(str(exe),str(d.out),home=str(d.home))
        wait(d.app.endpoint, "desktop agent", 65)
        d.app.front()
        made=d.app.tool("script_run", source='var c=app.project.items.addComp("Strips",1280,720,1,10,30); c.layers.addSolid([0.13,0.28,0.52],"Panel",320,240,1); c.openInViewer(); c.name;')
        print(label,made[:130],flush=True)
        assert "Strips" in made
        time.sleep(4)
        d.app.front()
        time.sleep(1)
        hwnd=U.GetForegroundWindow()
        pid=W.DWORD()
        U.GetWindowThreadProcessId(hwnd,C.byref(pid))
        assert pid.value==d.app.process.pid
        rect=W.RECT()
        assert U.GetWindowRect(hwnd,C.byref(rect))
        bounds=max(rect.left,0),max(0,rect.top),min(U.GetSystemMetrics(0),rect.right),min(U.GetSystemMetrics(1),rect.bottom)
        print(bounds,flush=True)
        assert bounds[2]>=1800
        ImageGrab.grab(bbox=bounds).save(art/(label+".png"))
    finally:
        d.stop()

try:
    resolution(1920,1080)
    time.sleep(2)
    for scale in [100,150]:
        for skin in ["adobe","bae-slate"]:
            for lang in ["zh","en"]:
                capture(lang,skin,scale)
finally:
    if original!=(1920,1080):
        resolution(*original)
