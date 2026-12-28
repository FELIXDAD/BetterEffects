"""second_screen.py: a second screen of 1920 x 1080 for this (hosted, thrown away) computer, right of the first."""
import ctypes as C, os, subprocess, sys, time, urllib.request, zipfile
from ctypes import wintypes as W
U = C.WinDLL("user32"); U.SetProcessDpiAwarenessContext(C.c_void_p(-4))

class Mode(C.Structure):
    _fields_ = [("name", W.WCHAR * 32), ("v", W.WORD * 2), ("size", W.WORD), ("extra", W.WORD), ("fields", W.DWORD),
                ("x", W.LONG), ("y", W.LONG), ("turn", W.DWORD), ("fixed", W.DWORD), ("s", C.c_short * 5), ("form", W.WCHAR * 32),
                ("log", W.WORD), ("bits", W.DWORD), ("w", W.DWORD), ("h", W.DWORD), ("flags", W.DWORD), ("hz", W.DWORD), ("more", W.DWORD * 8)]
class Device(C.Structure):
    _fields_ = [("cb", W.DWORD), ("name", W.WCHAR * 32), ("text", W.WCHAR * 128), ("state", W.DWORD), ("id", W.WCHAR * 128), ("key", W.WCHAR * 128)]

def devices():
    out, i = [], 0
    while True:
        d = Device(C.sizeof(Device))
        if not U.EnumDisplayDevicesW(None, i, C.byref(d), 0): return out
        out.append((d.name, d.text, d.state)); i += 1

def run(*a):
    r = subprocess.run(a, capture_output=True, text=True, timeout=180); print("$", *a, "->", r.returncode, (r.stdout + r.stderr).strip()[-600:], flush=True); return r

folder = os.path.abspath(sys.argv[1]); os.makedirs(folder, exist_ok=True); pack = os.path.join(folder, "idd.zip")
urllib.request.urlretrieve("https://www.amyuni.com/downloads/usbmmidd_v2.zip", pack)
zipfile.ZipFile(pack).extractall(folder)
root = next(d for d, _, f in os.walk(folder) if "usbmmidd.inf" in [x.lower() for x in f]); print(root, os.listdir(root), flush=True)
cat = next(os.path.join(root, f) for f in os.listdir(root) if f.lower().endswith(".cat"))
run("powershell", "-c", f"$s=Get-AuthenticodeSignature '{cat}'; $s.Status; $s.SignerCertificate.Subject; "
    f"Export-Certificate -Cert $s.SignerCertificate -FilePath '{folder}\\c.cer' | Out-Null; "
    f"Import-Certificate -FilePath '{folder}\\c.cer' -CertStoreLocation Cert:\\LocalMachine\\TrustedPublisher | Out-Null")
tool = os.path.join(root, "deviceinstaller64.exe"); os.chdir(root)
run(tool, "install", "usbmmidd.inf", "usbmmidd"); time.sleep(3)
run(tool, "enableidd", "1"); time.sleep(6)
run("DisplaySwitch.exe", "/extend"); time.sleep(5)
for d in devices(): print(d, flush=True)
first = next(n for n, _, s in devices() if s & 4)
def there(name):
    m = Mode(); m.size = C.sizeof(Mode); return (m.x, m.y, m.w, m.h) if U.EnumDisplaySettingsW(name, -1, C.byref(m)) else None
for name, text, state in devices():
    if name == first or "Mirage" in text or not ("USB" in text or state & 1): continue
    m = Mode(); m.size = C.sizeof(Mode); m.w, m.h, m.x, m.y, m.fields = 1920, 1080, there(first)[2], 0, 0x180020
    print("set", name, U.ChangeDisplaySettingsExW(name, C.byref(m), None, 1, None), flush=True)
    time.sleep(4)
print("now:", {n: there(n) for n, _, s in devices() if s & 1}, C.sizeof(Mode))
sys.exit(0 if sum(1 for _, _, s in devices() if s & 1) > 1 else 1)
