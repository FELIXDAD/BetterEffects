import ctypes as C
from ctypes import wintypes as W
import os, re, sys, time, winreg
from PIL import ImageGrab, ImageStat
from bae_window import Bae, U, until
from use_mouse import Mouse, middle
from press_keys import press

def rect(window):
    r=W.RECT()
    U.GetWindowRect(window,C.byref(r))
    return r.left,r.top,r.right,r.bottom

def children(b):
    out=[]
    def visit(w, _):
        pid = W.DWORD()
        U.GetWindowThreadProcessId(w,C.byref(pid))
        if pid.value == b.process.pid and w != b.window and U.IsWindowVisible(w):
            l,t,r,bot=rect(w)
            if r-l>130 and bot-t>90:
                out.append(w)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(visit),0)
    return out


from behind_others import Look
from PIL import Image
import json

def opened(b, restored=False):
    until(b.endpoint,90,"endpoint")
    b.prepared(180)
    if restored: U.SetForegroundWindow(b.window)
    else: b.front()
    time.sleep(4)
    return Mouse(b,"")

def trial(exe,kind):
    dest=os.path.abspath("floats/"+kind)
    os.makedirs(dest,exist_ok=True)
    b=Bae(exe,dest,{"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False},
          "info,bae_frame=debug,bae_ui_motion::viewer=debug,bae_ui_motion::playback=debug")
    try:
        d=opened(b)
        assert U.GetSystemMetrics(80)==1, "runner has multiple monitors"
        setup=d.script("""
        var c=app.project.items.addComp("Scene",360,240,1,20,25);
        var l=c.layers.addSolid([1,0,0],"Red",640,640,1);
        l.rotation.setValueAtTime(0,0); l.rotation.setValueAtTime(20,180);
        c.openInViewer(); "ready";
        """)
        assert "ready" in setup, setup[:300]
        d.settle()
        U.ShowWindow(b.window,9)
        time.sleep(1)
        U.SetWindowPos(b.window,0,50,45,1230,865,0x14)
        time.sleep(4)
        b.shot("one-screen")
        before=children(b)
        d.hand.click(d.middle("^Project · Panel Menu$"))
        time.sleep(3)
        b.shot("panel_menu")
        d.hand.click(d.middle("^Undock Panel$"))
        time.sleep(5)
        b.shot("undock")
        floats=[w for w in children(b) if w not in before]
        print(kind,"main",rect(b.window),"floats",[rect(w) for w in floats],flush=True)
        if floats:
            w=floats[0]
            left,top,right,bot=rect(w)
            start=((left+right)//2, top+12)
            dest_x=min(1640,1900-(right-left)//2)
            d.hand.go(start)
            d.hand.press()
            time.sleep(.65)
            samples=[]
            try:
                for i in range(1,33):
                    d.hand.put(round(start[0]+(dest_x-start[0])*i/32),round(start[1]+(95-start[1])*i/32))
                    time.sleep(.065)
                    shot=ImageGrab.grab()
                    x,y,xe,ye=rect(b.window)
                    l,t,r,bt=rect(w)
                    red=0
                    available=0
                    for a in range(x+110,xe-220,30):
                        for z in range(y+180,ye-340,30):
                            if l-15<a<r+15 and t-15<z<bt+15: continue
                            rgb=shot.getpixel((a,z))
                            available+=1
                            if rgb[0]>210 and max(rgb[1:])<45:red+=1
                    samples.append((available,red))
                    if i in (1,8,16,24,32) or red<2: shot.save(os.path.join(dest,"moving-%02d.png"%i))
            finally:
                d.hand.release()
            time.sleep(4)
            b.shot("outside")
            pos=rect(w)
            print("panel moved to",pos,"available / red pixels in the main window",samples,flush=True)
        U.SetForegroundWindow(b.window)
        time.sleep(2)
        press("Space")
        time.sleep(5)
        b.shot("play")
        playback0=json.loads(d.selection())["time_seconds"]
        start=os.path.getsize(b.log.name)
        then=time.perf_counter()
        time.sleep(10)
        elapsed=time.perf_counter()-then
        lines=Look(b).said(start)
        playback1=json.loads(d.selection())["time_seconds"]
        print(kind,"project seconds",playback0,playback1,flush=True)
        count=lines.count(" bae_frame: ")
        times=re.findall(r"asked ([\d.]+) s",lines)
        print(kind,"painted",count,"seconds",elapsed,"frames/s",round(count/elapsed,2),"preview times",len(set(times)),times[:2],times[-2:],flush=True)
        print([l[-210:] for l in lines.splitlines() if "bae_frame" in l][:1],flush=True)
        press("Space")
        time.sleep(2)
        b.shot("stopped")
        assert playback0!=playback1 and count>0, "playback did not advance"
        if kind=="before":
            assert not floats, "expected embedded panel in the release build"
            return
        assert floats and pos[0]>rect(b.window)[2],"panel still inside"
        assert min(red for available,red in samples)>=2,"main picture disappeared during movement"
        d.script("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1")
        b.process.wait(timeout=45)
        b.log.close()
        old=b.home
        n=b.shots
        b=Bae(exe,dest,home=old)
        b.shots=n
        d=opened(b,True)
        d.script('var c=app.project.items.addComp("Reopened",360,240,1,3,25); c.openInViewer(); "ready"')
        d.settle()
        time.sleep(4)
        b.shot("reopened")
        boxes=[rect(w) for w in children(b)]
        print("reopened",boxes,"expected",pos,flush=True)
        assert any(max(abs(a-c) for a,c in zip(p,pos))<=16 for p in boxes),"panel did not return to its position"
        assert count>0
    finally:
        b.shot("end")
        if b.process.poll() is None:b.process.kill()
        b.process.wait()

os.environ["BAE_LANG"]="en"
os.environ.pop("BAE_NATIVE_FLOATING",None)
trial(os.path.abspath(sys.argv[1]),sys.argv[2])
