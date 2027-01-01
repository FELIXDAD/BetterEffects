"""Inspect the layouts the native save dialog offers to its own custom controls."""
import ctypes as C
from ctypes import wintypes as W
from pathlib import Path
import os
import threading
import time

assert os.name=="nt" and os.getenv("GITHUB_ACTIONS")=="true"
from comtypes import GUID, COMMETHOD, IUnknown, CoCreateInstance, HRESULT
from PIL import ImageGrab
U=C.windll.user32
U.SetProcessDpiAwarenessContext(-4)
out=Path("results")
out.mkdir(exist_ok=True)
class Dialog(IUnknown):
    _iid_=GUID("{84bccd23-5fde-4cdb-aea4-af64b83d78ab}")
    _methods_=[COMMETHOD([],HRESULT,"Show",(["in"],W.HWND,"parent"))]
class Controls(IUnknown):
    _iid_=GUID("{e6fdd21a-163f-4975-9c8c-a69f1ba37034}")
    _methods_=[COMMETHOD([],HRESULT,n,*[(["in"],dict(i=W.UINT,s=W.LPCWSTR,b=W.BOOL)[t],"p"+str(i)) for i,t in enumerate(s)]) for n,s in [
     ("enable","i"),("addMenu","is"),("addButton","is"),("addCombo","i"),("addRadio","i"),
     ("check","isb"),("edit","is"),("sep","i"),("text","is"),("label","is"),("getState",""),("setState","ii"),
     ("getEdit",""),("setEdit","is"),("getCheck",""),("setCheck","ib"),("addItem",""),("rmItem",""),("rmAll",""),
     ("getItem",""),("setItem",""),("getSelected",""),("setSelected",""),("start","is"),("end",""),("prominent","i")
    ]]
def snapshot(name):
    for _ in range(80):
        time.sleep(.15)
        w=U.GetForegroundWindow()
        pid=W.DWORD()
        U.GetWindowThreadProcessId(w,C.byref(pid))
        if pid.value==os.getpid() and U.IsWindowVisible(w):
            break
    else:
        return
    time.sleep(.85)
    @C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
    def grab(hwnd,_):
        if not U.IsWindowVisible(hwnd):
            return 1
        rect=W.RECT()
        U.GetWindowRect(hwnd,C.byref(rect))
        cls=C.create_unicode_buffer(128)
        text=C.create_unicode_buffer(128)
        U.GetClassNameW(hwnd,cls,128)
        U.GetWindowTextW(hwnd,text,128)
        flags=U.GetWindowLongW(hwnd,-16)&0xFFFFFFFF
        if cls.value in ("Edit","Button","DirectUIHWND","Static") or rect.top>400:
            print(hwnd,U.GetParent(hwnd),cls.value,repr(text.value),hex(flags),U.GetDlgCtrlID(hwnd),rect.left,rect.top,rect.right,rect.bottom)
        return 1
    U.EnumChildWindows(w,grab,0)
    ImageGrab.grab().save(out/(name+".png"))
    U.PostMessageW(w,0x10,0,0)
for mode in ("group","other"):
    print(mode,flush=True)
    obj=CoCreateInstance(GUID("{c0b4e2f3-ba21-4773-8dba-335ec946eb8b}"),interface=Dialog)
    f=obj.QueryInterface(Controls)
    f.start(3,"")
    f.check(1,"Save in subfolder",True)
    f.edit(2,"First")
    f.end()
    f.start(6,"")
    f.check(4,"With label",True)
    f.edit(5,"Second")
    try: f.label(5,"    ")
    except Exception as error: print(error)
    f.end()
    if mode=="group":
        f.start(9,"")
        f.check(7,"Nested",True)
        try:
            f.start(10,"")
            f.edit(8,"Third")
            f.end()
        except Exception as error: print("No nesting",error)
        try: f.end()
        except Exception as error: print(error)
    else:
        f.check(7,"Prominent",True)
        f.prominent(7)
        f.edit(8,"Fourth")
    thread=threading.Thread(target=snapshot,args=(mode,),daemon=True)
    thread.start()
    try: obj.Show(None)
    except OSError as error: print(error)
    except Exception as error: print(error)
    thread.join()
