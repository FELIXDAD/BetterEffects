"""Run UI checks on a temporary desktop without touching first-run settings."""
import ctypes as C, os, sys, subprocess, time
from ctypes import wintypes as W
U=C.WinDLL("user32", use_last_error=True)
K=C.WinDLL("kernel32", use_last_error=True)
class Startup(C.Structure):
    _fields_=[("cb",W.DWORD),("reserved",W.LPWSTR),("desktop",W.LPWSTR),("title",W.LPWSTR),
              ("params",W.DWORD*8),("show",W.WORD),("extra",W.WORD),("rest",C.c_void_p),("stdio",W.HANDLE*3)]
class Info(C.Structure):
    _fields_=[("process",W.HANDLE),("thread",W.HANDLE),("pid",W.DWORD),("tid",W.DWORD)]
U.CreateDesktopW.argtypes=[W.LPCWSTR,W.LPCWSTR,C.c_void_p,W.DWORD,W.DWORD,C.c_void_p]
U.CreateDesktopW.restype=U.GetThreadDesktop.restype=W.HANDLE
U.SwitchDesktop.argtypes=U.CloseDesktop.argtypes=K.CloseHandle.argtypes=[W.HANDLE]
K.CreateProcessW.argtypes=[W.LPCWSTR,W.LPWSTR,C.c_void_p,C.c_void_p,W.BOOL,W.DWORD,C.c_void_p,W.LPCWSTR,C.POINTER(Startup),C.POINTER(Info)]
K.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD]
K.GetExitCodeProcess.argtypes=[W.HANDLE,C.POINTER(W.DWORD)]
original=U.GetThreadDesktop(K.GetCurrentThreadId())
name="BAE_UI_"+str(os.getpid())
desktop=U.CreateDesktopW(name,None,None,0,0x1ff,None)
assert desktop and original,C.get_last_error()
try:
    assert U.SwitchDesktop(desktop),C.get_last_error()
    info=Info()
    startup=Startup()
    startup.cb=C.sizeof(startup)
    startup.desktop=name
    cmd=C.create_unicode_buffer(subprocess.list2cmdline([sys.executable,*sys.argv[1:]]))
    assert K.CreateProcessW(sys.executable,cmd,None,None,True,0,None,None,C.byref(startup),C.byref(info)),C.get_last_error()
    K.CloseHandle(info.thread)
    assert K.WaitForSingleObject(info.process,500000)==0
    code=W.DWORD()
    assert K.GetExitCodeProcess(info.process,C.byref(code))
    K.CloseHandle(info.process)
    sys.exit(code.value)
finally:
    U.SwitchDesktop(original)
    U.CloseDesktop(desktop)
