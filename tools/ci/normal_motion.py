"""Request client area animations just for this disposable runner's desktop session."""
import ctypes as c
import subprocess

spi = c.WinDLL("user32", use_last_error=True).SystemParametersInfoW
spi.argtypes = [c.c_uint, c.c_uint, c.c_void_p, c.c_uint]
spi.restype = c.c_int

def animations():
    value = c.c_int(0)
    if not spi(4162, 0, c.byref(value), 0):
        raise c.WinError(c.get_last_error())
    return value.value != 0

def enable(value):
    if not spi(4163, 0, c.c_void_p(int(value)), 0):
        raise c.WinError(c.get_last_error())

previous = animations()
try:
    if not previous:
        enable(True)
    print("Hosted desktop client area animation:", animations(), flush=True)
    assert animations()
    subprocess.run(["target/debug/bae.exe"], check=True, timeout=600)
finally:
    if not previous:
        enable(False)
