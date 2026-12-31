"""Read the signed setup window on a disposable CI VM. No actions, no saved images."""
import os,sys,time,subprocess,ctypes
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS')=='true' and sys.platform=='win32'
import win32gui as gui, win32process as process, win32ui, psutil
from pywinauto import Desktop
import numpy as np
from rapidocr_onnxruntime import RapidOCR
ocr=RapidOCR()
def inspect(h):
    left,top,right,bottom=gui.GetWindowRect(h)
    w=right-left
    d=bottom-top
    print('window',gui.GetClassName(h),gui.GetWindowText(h),w,d)
    for api in ('win32','uia'):
        try:
            root=Desktop(backend=api).window(handle=h).wrapper_object()
            for item in root.descendants()[:60]:
                if item.is_visible():
                    print(api,item.friendly_class_name(),item.window_text()[:70])
        except Exception as error:print(api,type(error).__name__)
    if not (100<w<2500 and 80<d<2000):return
    dc=gui.GetWindowDC(h)
    src=win32ui.CreateDCFromHandle(dc)
    mem=src.CreateCompatibleDC()
    bm=win32ui.CreateBitmap()
    bm.CreateCompatibleBitmap(src,w,d)
    mem.SelectObject(bm)
    for flag in [2,0]:
        ok=ctypes.windll.user32.PrintWindow(h,mem.GetSafeHdc(),flag)
        im=np.frombuffer(bm.GetBitmapBits(True),dtype=np.uint8).reshape((d,w,4))[:,:,:3].copy()
        print('window capture',ok,int(im.max()),int(im.min()))
        if ok and im.max()!=im.min():
            results,_=ocr(im)
            if results:
                for box,line,confidence in results[:40]:
                    print('text',box[0],line[:120])
                break
    gui.DeleteObject(bm.GetHandle())
    mem.DeleteDC()
    src.DeleteDC()
    gui.ReleaseDC(h,dc)
exe=Path(sys.argv[1]).resolve()
assert exe.is_relative_to(Path(os.environ['RUNNER_TEMP']).resolve())
p=subprocess.Popen([str(exe)])
known={p.pid}
try:
    for i in range(10):
        time.sleep(0.6)
        for q in psutil.process_iter(['pid','ppid']):
            if q.info['ppid'] in known:known.add(q.pid)
    windows=[]
    def visit(h,unused):
        if gui.IsWindowVisible(h) and process.GetWindowThreadProcessId(h)[1] in known:
            windows.append(h)
        return True
    gui.EnumWindows(visit,None)
    print('setup status',p.poll(),'processes',len(known),'windows',len(windows))
    for h in windows: inspect(h)
finally:
    if p.poll() is None:p.terminate()
