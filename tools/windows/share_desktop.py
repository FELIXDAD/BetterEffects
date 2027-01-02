"""Create a disposable test desktop on a GitHub-hosted Windows runner only."""
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import uuid


class Startup(C.Structure):
    _fields_ = [("cb", W.DWORD), ("reserved", W.LPWSTR), ("desktop", W.LPWSTR),
                ("title", W.LPWSTR), ("fields", W.DWORD * 8),
                ("show", W.WORD), ("n", W.WORD), ("extra", C.c_void_p),
                ("input", W.HANDLE), ("output", W.HANDLE), ("error", W.HANDLE)]


class Child(C.Structure):
    _fields_ = [("proc", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


def launch():
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise RuntimeError("only for CI")
    u = C.WinDLL("user32", use_last_error=True)
    k = C.WinDLL("kernel32", use_last_error=True)
    u.CreateDesktopW.argtypes = [W.LPCWSTR, W.LPCWSTR, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
    u.CreateDesktopW.restype = W.HANDLE
    u.CloseDesktop.argtypes = [W.HANDLE]
    k.CreateProcessW.argtypes = [W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL,
                                 W.DWORD, C.c_void_p, W.LPCWSTR, C.c_void_p, C.c_void_p]
    k.CloseHandle.argtypes = [W.HANDLE]
    k.WaitForSingleObject.argtypes = [W.HANDLE, W.DWORD]
    k.GetExitCodeProcess.argtypes = [W.HANDLE, C.c_void_p]
    name = "bae-check-" + uuid.uuid4().hex
    desk = u.CreateDesktopW(name, None, None, 0, 0x000f01ff, None)
    if not desk:
        raise C.WinError(C.get_last_error())
    owner = Path(__file__).with_name("share_fixture.py")
    with tempfile.TemporaryDirectory() as out:
        log = Path(out, "result.log")
        cmd = subprocess.list2cmdline([sys.executable, "-X", "utf8", "-u", str(owner),
                                       sys.argv[1], str(log), sys.argv[2]])
        start, child = Startup(), Child()
        start.cb, start.desktop = C.sizeof(start), name
        try:
            if not k.CreateProcessW(sys.executable, C.create_unicode_buffer(cmd), None, None,
                                    False, 0x08000000, None, None, C.byref(start), C.byref(child)):
                raise C.WinError(C.get_last_error())
            status = W.DWORD()
            k.CloseHandle(child.thread)
            try:
                if k.WaitForSingleObject(child.proc, 540_000) != 0:
                    raise RuntimeError("fixture timed out")
                if not k.GetExitCodeProcess(child.proc, C.byref(status)):
                    raise C.WinError(C.get_last_error())
                return status.value
            finally:
                k.CloseHandle(child.proc)
        finally:
            if log.is_file():
                print(log.read_text(encoding="utf-8"))
            u.CloseDesktop(desk)


if __name__ == "__main__":
    sys.exit(launch())
