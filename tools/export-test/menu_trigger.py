import time
"""Issue a render-queue export while the window previews a different picture."""
from bae_window import Bae
def launch_queue(b):
    import ctypes as C, ctypes.wintypes as W
    U=C.WinDLL('user32',use_last_error=True)
    U.GetMenu.restype=U.GetSubMenu.restype=W.HMENU
    U.GetMenu.argtypes=[W.HWND]
    U.GetSubMenu.argtypes=U.GetMenuItemID.argtypes=[W.HMENU,C.c_int]
    U.GetMenuItemCount.argtypes=[W.HMENU]
    U.GetMenuStringW.argtypes=[W.HMENU,W.UINT,W.LPWSTR,C.c_int,W.UINT]
    U.GetMenuState.argtypes=[W.HMENU,W.UINT,W.UINT]
    U.PostMessageW.argtypes=[W.HWND,W.UINT,W.WPARAM,W.LPARAM]
    U.GetWindowThreadProcessId.argtypes=[W.HWND,C.POINTER(W.DWORD)]
    def walk(menu,depth):
        assert menu and depth<14
        for i in range(U.GetMenuItemCount(menu)):
            a=C.create_unicode_buffer(256)
            U.GetMenuStringW(menu,i,a,256,0x400)
            label=a.value.partition('\t')[0].replace('&','')
            sub=U.GetSubMenu(menu,i)
            if sub:yield from walk(sub,depth+1)
            elif label in ('TrialRender016.jsx','TrialRender016'):
                assert not U.GetMenuState(menu,i,0x400)&3
                yield U.GetMenuItemID(menu,i)
    end=time.monotonic()+12
    while True:
        h=b.find()
        if h and U.GetMenu(h):break
        assert time.monotonic()<end,'No owned main window and menu'
        time.sleep(.15)
    menu=U.GetMenu(h);assert menu,'No application menu'
    ids=list(walk(menu,0))
    assert len(ids)==1 and 0<ids[0]<65536,ids
    pid=W.DWORD()
    U.GetWindowThreadProcessId(h,C.byref(pid))
    assert pid.value==b.process.pid and b.process.poll() is None
    assert U.PostMessageW(h,0x111,ids[0],0)

