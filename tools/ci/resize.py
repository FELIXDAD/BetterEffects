"""Inspect the Windows native control during a user resize. Runs on an isolated runner only."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import os
import time

assert os.name=="nt" and os.getenv("GITHUB_ACTIONS")=="true"
from PIL import ImageGrab
U=C.windll.user32
U.SetProcessDpiAwarenessContext(-4)
out=Path(os.environ["RESIZE_DIR"])
out.mkdir(exist_ok=True)
def rect(h):
    r=W.RECT()
    U.GetWindowRect(h,C.byref(r))
    return r.left,r.top,r.right,r.bottom
def caption(h):
    v=C.create_unicode_buffer(256)
    U.GetWindowTextW(h,v,256)
    return v.value
for _ in range(100):
    time.sleep(.15)
    dialog=U.FindWindowW("#32770","Native sizing test")
    if not dialog: continue
    pid=W.DWORD()
    U.GetWindowThreadProcessId(dialog,C.byref(pid))
    if pid.value==os.getppid() and U.IsWindowVisible(dialog):
        break
else:
    raise RuntimeError("no test dialog in parent")
try:
    time.sleep(1)
    results=[]
    for ix,(w,h) in enumerate([(1070,660),(1210,720),(870,650),(1120,706)]):
        assert U.MoveWindow(dialog,60,55,w,h,True)
        time.sleep(.8)
        controls={}
        @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
        def record(hwnd,_):
            name=caption(hwnd)
            if name in ("Existing","Save in subfolder","保存到子文件夹"):
                controls[name]=(rect(hwnd),rect(U.GetParent(hwnd)))
            return 1
        U.EnumChildWindows(dialog,record,0)
        print("RESIZE",ix,w,h,controls,flush=True)
        if not (controls.get("Save in subfolder") or controls.get("保存到子文件夹")) or "Existing" not in controls:
            ImageGrab.grab().save(out/f"missing-{ix}.png")
            results.append(False)
            continue
        box,host=controls.get("Save in subfolder") or controls.get("保存到子文件夹")
        field,outer=controls["Existing"]
        ImageGrab.grab((box[0]-18,box[1]-10,max(box[2],outer[2])+20,max(outer[3],box[3]+30)+10)).save(out/f"resized-{ix}.png")
        results.append(field[0]-box[0]==17 and outer[2]==field[2] and outer[3]==field[3] and field[2]-field[0]>80)
    print("RESIZE OK",results,flush=True)
    assert all(results)
finally:
    U.PostMessageW(dialog,0x10,0,0)
