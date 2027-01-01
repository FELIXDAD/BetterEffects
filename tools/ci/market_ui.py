"""Capture the signed catalog on an isolated GitHub Windows desktop."""
import ctypes as C
from ctypes import wintypes as W
import json
import os
from pathlib import Path
import re
import sys
import time
from PIL import ImageGrab
sys.path.insert(0,str(Path.cwd()/"tools/windows"))
from seal_ui import Desktop, mid, wait, U, press
from plugin_market import ALL, FILE

assert os.environ["RUNNER_ENVIRONMENT"]=="github-hosted" and sys.platform=="win32"
base=Path(os.environ["RUNNER_TEMP"])
art=base/"market-ui"
art.mkdir()
failures=[]


def check_ui(version,lang):
    os.environ.update(SEAL_LANG=lang, BAE_GPU_VALIDATION="0")
    exe=base/("bin-"+version)/"bae.exe"
    assert exe.exists()
    d=Desktop(exe,base/("desktop-"+version+"-"+lang))
    chinese=lang=="zh"
    name="Agent 小伙伴" if chinese else "Agent Companions"
    old=version=="glide"
    place=("皮肤" if old else "响应动效") if chinese else ("Skin" if old else "Response Motion")
    license_name="LicenseRef-Agent-Companions" if old else ("见许可证文件" if chinese else "See license file")
    key="^(Agent 小伙伴|Agent Companions)$"
    settings=d.home/"config/preferences.json"
    settings.write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{
        "appearance.language":"zh-CN" if chinese else "en",
        "appearance.skin":"adobe","appearance.color_theme":"darkest",
        "startup_repair.enable_home_screen":False,"memory_cpu.performance_level_asked":True,
        "agent.mcp_endpoint":True,"updates.check_automatically":False,
        "updates.install_automatically":False,"previews.cache_frames_when_idle":False,
    }}),encoding="utf-8")

    def snapshot(label):
        time.sleep(1.0)
        hwnd=U.GetForegroundWindow()
        pid=W.DWORD()
        U.GetWindowThreadProcessId(hwnd,C.byref(pid))
        assert pid.value==d.app.process.pid
        rect=W.RECT()
        assert U.GetWindowRect(hwnd,C.byref(rect))
        bounds=max(rect.left,0),max(0,rect.top),min(U.GetSystemMetrics(0),rect.right),min(U.GetSystemMetrics(1),rect.bottom)
        dest=art/((version+"-"+lang+"-"+label)+".png")
        ImageGrab.grab(bbox=bounds).save(dest)
        print(dest.name,bounds,flush=True)

    try:
        d.open()
        if chinese:
            d.menu("窗口","插件市场...")
        else:
            d.d.open_market()
        wait(lambda:d.find(ALL),"market",24)
        wait(lambda:d.find(FILE),"market field",30)
        time.sleep(4)
        shown=d.d.shown(key)
        for turn in range(18):
            if shown:
                break
            d.d.hand.wheel(d.d.cards(),40 if turn%7==0 else -2)
            d.d.settle(2)
            shown=d.d.shown(key)
        assert shown, "market listing"
        snapshot("card")
        d.click(mid(shown))
        wait(lambda:d.find("^"+re.escape(license_name)+"$"),license_name,20)
        wait(lambda:d.find("> "+place+"$"),"destination "+place,12)
        snapshot("detail")
        field=d.box("^"+re.escape(license_name)+"$")
        for _ in range(5):
            press("Ctrl+=")
            time.sleep(.48)
        time.sleep(1)
        if d.find("^"+re.escape(license_name)+"$"):
            large=d.box("^"+re.escape(license_name)+"$")
            print("link bounds",field,large,flush=True)
            snapshot("larger")
    except Exception as e:
        print("Desktop check",version,lang,repr(e),flush=True)
        failures.append((version,lang,str(e)))
        if d.app and d.app.process.poll() is None:
            snapshot("last-visible")
            print("market labels",[n for n,*_ in d.rows() if re.search("Market|伙伴|市场|Agent|Appearance|License|外观|许可|Window|窗口|全部插件|安装",n)][:35],flush=True)
    finally:
        d.stop()


for tag in ("glide","market"):
    for lang in ("zh","en"):
        check_ui(tag,lang)
assert not failures,failures
