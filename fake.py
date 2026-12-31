import ctypes as C
from ctypes import wintypes as W
u=C.windll.user32
h=W.HANDLE
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
class Class(C.Structure):
    _fields_=[('style',W.UINT),('proc',h),('c',C.c_int),('w',C.c_int),('inst',h),('icon',h),('cursor',h),('back',h),('menu',W.LPCWSTR),('name',W.LPCWSTR)]
get=C.windll.kernel32.GetModuleHandleW
get.restype=h
inst=get(None)
cls=Class(proc=C.cast(u.DefWindowProcW,h),name='MenuProbe',inst=inst,back=6)
assert u.RegisterClassW(C.byref(cls))
u.CreateWindowExW.restype=h
u.CreateMenu.restype=h
u.CreatePopupMenu.restype=h
u.AppendMenuW.argtypes=[h,W.UINT,C.c_size_t,W.LPCWSTR]
m=u.CreateMenu()
for n in ('&File','&Edit','&Composition','&Layer','Effe&ct','&Window','&Help'):
    pop=u.CreatePopupMenu()
    for i in range(50 if n=='Effe&ct' else 3):
        flags=32 if i==25 else 0
        if n=='Effe&ct' and i==5:
            sub=u.CreatePopupMenu()
            for j in range(12):u.AppendMenuW(sub,0,100+j,f'row {j}')
            u.AppendMenuW(pop,16,sub,'Sapphire test')
        else:u.AppendMenuW(pop,flags,1+i,f'entry {i}')
    u.AppendMenuW(m,16,pop,n)
wnd=u.CreateWindowExW(0,'MenuProbe','Example',0x10cf0000,30,30,850,510,None,h(m),h(inst),None)
assert wnd
msg=W.MSG()
while u.GetMessageW(C.byref(msg),None,0,0):
    u.TranslateMessage(C.byref(msg))
    u.DispatchMessageW(C.byref(msg))
