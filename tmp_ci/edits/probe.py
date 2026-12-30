"""probe.py <folder with movies>: which time Windows' Media Foundation gives each picture of a movie, at three places: out of the file (not decoded), from the software decoder, from the graphics card's.
The pictures say which one they are (make.py). `+0`: picture k comes at frame k; `+2`: two frames late. Also after a jump to frame 20. Python alone, by the COM tables."""
import ctypes as C, os, struct, sys, uuid
from ctypes import wintypes as T
W, H, F = 320, 180, 10; RATE = {"29": 30000 / 1001, "2997": 30000 / 1001, "30": 30., "60": 60.}
VIDEO, AUDIO, ALL = 0xFFFFFFFC, 0xFFFFFFFD, 0xFFFFFFFE; P = C.c_void_p
def guid(t): return (C.c_ubyte * 16)(*uuid.UUID(t).bytes_le)
MANAGER, NO_DXVA, HARDWARE, PROCESSING = (guid(t) for t in ("ec822da2-e1e9-4b29-a0d8-563c719f5269", "aa456cfd-3943-4a1e-a77d-1838c0ea2e35", "a634a91c-822b-41b9-a494-4de4643612b0", "0f81da2c-b537-4672-a8b2-a681b17307a3"))
MAJOR, SUB, IS_VIDEO, NV12, RATE_KEY, LONG = (guid(t) for t in ("48eba18e-f8c9-4687-bf11-0a74c9f96a8f", "f7e34c9a-42e8-4714-b74b-cb29d72c35e5", "73646976-0000-0010-8000-00aa00389b71", "3231564e-0000-0010-8000-00aa00389b71", "c459a2e8-3d2c-4e44-b132-fee5156c7bb0", "6c990d33-bb8e-477a-8598-0d5d96fcd88a"))
THREADS = guid("9b7e4e00-342c-4106-a19f-4f2704f689f0")
def ok(hr, what):
    if hr & 0x80000000: raise OSError("%s %08x" % (what, hr & 0xffffffff))
def call(p, i, kinds, *args, what=""):
    table = C.cast(p, C.POINTER(C.POINTER(P)))[0]; hr = C.WINFUNCTYPE(C.c_long, P, *kinds)(table[i])(p, *args); ok(hr, what or "method %d" % i); return hr
def release(p):
    if p: C.WINFUNCTYPE(C.c_ulong, P)(C.cast(p, C.POINTER(C.POINTER(P)))[0][2])(p)
ole, plat, rw = C.WinDLL("ole32"), C.WinDLL("mfplat"), C.WinDLL("mfreadwrite")
ole.CoInitializeEx(None, 0); ok(plat.MFStartup(C.c_ulong(0x20070), C.c_ulong(0)), "MFStartup")
def version(path):
    v = C.WinDLL("version"); n = v.GetFileVersionInfoSizeW(path, None)
    if not n: return "none"
    b = C.create_string_buffer(n); v.GetFileVersionInfoW(path, 0, n, b); q, l = P(), C.c_uint(); v.VerQueryValueW(b, "\\", C.byref(q), C.byref(l)); d = C.cast(q, C.POINTER(C.c_uint32)); return "%d.%d.%d.%d" % (d[2] >> 16, d[2] & 65535, d[3] >> 16, d[3] & 65535)
import winreg
k = winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"); g = lambda n: str(winreg.QueryValueEx(k, n)[0]) if n else ""
def try_(n):
    try: return g(n)
    except OSError: return "-"
print("Windows:", try_("ProductName"), try_("DisplayVersion"), "build", try_("CurrentBuild") + "." + try_("UBR"), try_("InstallationType")); sys32 = os.path.join(os.environ["SystemRoot"], "System32")
print("files:", ", ".join("%s %s" % (f, version(os.path.join(sys32, f))) for f in ("mfmp4srcsnk.dll", "mfplat.dll", "mfreadwrite.dll", "msmpeg2vdec.dll", "hevcdecoder.dll")))
def handler(ext):
    try: return ", ".join(winreg.EnumValue(h, i)[1] for h in [winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, "\\".join(("SOFTWARE", "Microsoft", "Windows Media Foundation", "ByteStreamHandlers", ext)))] for i in range(winreg.QueryInfoKey(h)[1]))
    except OSError as e: return repr(e)
print("who opens .mp4:", handler(".mp4"), "| video/mp4:", handler("video/mp4"), flush=True)
manager = None
def card():
    global manager
    if manager is None:
        d3d = C.WinDLL("d3d11"); device, level, context = P(), C.c_uint(), P()
        ok(d3d.D3D11CreateDevice(None, 1, None, 0x800 | 0x20, None, 0, 7, C.byref(device), C.byref(level), C.byref(context)), "D3D11CreateDevice"); threads = P(); call(device, 0, [P, P], C.byref(THREADS), C.byref(threads), what="threads")
        C.WINFUNCTYPE(C.c_int, P, C.c_int)(C.cast(threads, C.POINTER(C.POINTER(P)))[0][5])(threads, 1); token, m = C.c_uint(), P(); ok(plat.MFCreateDXGIDeviceManager(C.byref(token), C.byref(m)), "device manager"); call(m, 7, [P, C.c_uint], device, token, what="ResetDevice"); manager = m
    return manager
def open_(path, how):
    a = P(); ok(plat.MFCreateAttributes(C.byref(a), 4), "attributes"); u32 = lambda key, v: call(a, 21, [P, C.c_uint], C.byref(key), v)
    if how == "card": call(a, 27, [P, P], C.byref(MANAGER), card())
    u32(NO_DXVA, how != "card"); u32(HARDWARE, how == "card"); u32(PROCESSING, 1); r = P(); ok(rw.MFCreateSourceReaderFromURL(C.c_wchar_p(path), a, C.byref(r)), "open")
    call(r, 4, [C.c_ulong, C.c_int], ALL, 0); call(r, 4, [C.c_ulong, C.c_int], VIDEO, 1)
    if how != "file":
        t = P(); ok(plat.MFCreateMediaType(C.byref(t)), "type"); call(t, 24, [P, P], C.byref(MAJOR), C.byref(IS_VIDEO)); call(t, 24, [P, P], C.byref(SUB), C.byref(NV12)); call(r, 7, [C.c_ulong, P, P], VIDEO, None, t, what="NV12")
    return r
def read(r):
    """Flags, time in 100 ns, which picture it is (-1: does not say); None at the end."""
    for _ in range(200):
        at, flags, time, sample = C.c_ulong(), C.c_ulong(), C.c_longlong(), P(); call(r, 9, [C.c_ulong, C.c_ulong, P, P, P, P], VIDEO, 0, C.byref(at), C.byref(flags), C.byref(time), C.byref(sample), what="ReadSample")
        if sample: return time.value, sample
        if flags.value & 2: return None
def fields(g, size, w, h):
    """The number in NV12 of a picture of w x h, whatever it is padded to; -1: it says none."""
    up = lambda v, n: -(-v // n) * n; ways = [(a, b) for a in dict.fromkeys((w, up(w, 16), up(w, 32), up(w, 64), up(w, 128), up(w, 256))) for b in dict.fromkeys((h, up(h, 4), up(h, 8), up(h, 16), up(h, 32), up(h, 64), up(h, 128)))]
    wide = next((a for a, b in ways if size == a * b * 3 // 2), None); n = 0
    if wide is None: raise OSError("a picture of %d bytes" % size)
    for i in range(F):
        x = (2 * i + 1) * w // (2 * F); top, low = g[h // 4 * wide + x], g[h * 3 // 4 * wide + x]
        if abs(top - low) < 100: return -1
        n = n * 2 + (top > low)
    return n
def number(sample):
    b, data, most, size = P(), P(), C.c_ulong(), C.c_ulong(); call(sample, 41, [P], C.byref(b), what="contiguous"); call(b, 3, [P, P, P], C.byref(data), C.byref(most), C.byref(size), what="Lock"); g = C.string_at(data, size.value); call(b, 4, []); release(b)
    return fields(g, size.value, W, H)
def look(path, how, rate):
    r = open_(path, how); got, jump = [], ""
    for _ in range(100):
        s = read(r)
        if s is None: break
        got.append((s[0] * rate / 1e7, number(s[1]) if how != "file" else None)); release(s[1])
    v = (C.c_ubyte * 24)(); struct.pack_into("<HHHHq", v, 0, 20, 0, 0, 0, round(20 * 1e7 / rate)); call(r, 8, [P, P], C.byref((C.c_ubyte * 16)()), C.byref(v), what="jump")
    s = read(r); jump = "after a jump to 20: time %.2f" % (s[0] * rate / 1e7) + (" picture %d" % number(s[1]) if how != "file" else "") if s else "after a jump: nothing"; release(r)
    if how == "file": t = sorted(a for a, _ in got); return "%d, in the file's order %s; the first shown at %.2f, the last %.2f | %s" % (len(got), " ".join("%.2f" % a for a, _ in got[:5]), t[0], t[-1], jump)
    off = sorted({round(a - n, 2) for a, n in got if n >= 0}); return "%d pictures, times less numbers: %s; first ones %s | %s" % (len(got), off, " ".join("%d@%.2f" % (n, a) for a, n in got[:4]), jump)
def packets(path):
    """The sound's first packets as they are in the file, in milliseconds; and the first ones after a jump to 0.8 s."""
    a = P(); ok(plat.MFCreateAttributes(C.byref(a), 4), "attributes"); r = P(); ok(rw.MFCreateSourceReaderFromURL(C.c_wchar_p(path), a, C.byref(r)), "open"); call(r, 4, [C.c_ulong, C.c_int], ALL, 0)
    try: call(r, 4, [C.c_ulong, C.c_int], AUDIO, 1)
    except OSError: return None
    def some(n):
        out = []
        for _ in range(n):
            at, flags, time, sample = C.c_ulong(), C.c_ulong(), C.c_longlong(), P(); call(r, 9, [C.c_ulong, C.c_ulong, P, P, P, P], AUDIO, 0, C.byref(at), C.byref(flags), C.byref(time), C.byref(sample), what="sound")
            if not sample: break
            out.append("%.1f" % (time.value / 1e4)); release(sample)
        return " ".join(out)
    first = some(5); v = (C.c_ubyte * 24)(); struct.pack_into("<HHHHq", v, 0, 20, 0, 0, 0, 8000000); call(r, 8, [P, P], C.byref((C.c_ubyte * 16)()), C.byref(v), what="jump"); return "packets at %s ms; after a jump to 800: %s" % (first, some(3))
def jumps(path, how, first):
    """After a jump to the time of the pictures 5, 30, 37, 60, 95 (0 is the first one shown, `first`), as the reader counts (+ how late it gives the first picture it should) and as it is right: which picture comes first."""
    r = open_(path, how); all_ = []
    while (s := read(r)) is not None: all_.append((s[0], number(s[1]))); release(s[1])
    late = next(t for t, n in all_ if n == 99) - (99 - first) * 400000; out = []
    for add, what in ((late, "its own times (%+.0f)" % (late / 4e5)), (0, "right times")):
        got = []
        for n in (5, 30, 37, 60, 95):
            if n < first: continue
            v = (C.c_ubyte * 24)(); struct.pack_into("<HHHHq", v, 0, 20, 0, 0, 0, max(0, (n - first) * 400000 + add)); call(r, 8, [P, P], C.byref((C.c_ubyte * 16)()), C.byref(v), what="jump"); s = read(r)
            got.append("%d>%s" % (n, "nothing" if s is None else "%d@%.0f" % (number(s[1]), (s[0] - late) / 4e5 + first))); s and release(s[1])
        out.append(what + ": " + " ".join(got))
    release(r); return " | ".join(out)
folder = os.path.abspath(sys.argv[1])
for name in sorted(os.listdir(folder)):
    if not name.endswith(".mp4") or len(sys.argv) > 2 and not name.startswith(sys.argv[2]): continue
    W, H = (2400, 1440) if name.startswith("large") else (320, 180); rate = next((r for k_, r in RATE.items() if "-%s-" % k_ in name + "-"), 25.); print("== %s (%.2f)" % (name, rate))
    if name.startswith("gop10"):
        for how in ("software", "card"):
            try: print("  %-8s %s" % (how, jumps(os.path.join(folder, name), how, 25 if "cut25" in name else 0)))
            except Exception as e: print("  %-8s FAILED %r" % (how, e))
        continue
    for how in ("file", "software", "card"):
        try: print("  %-8s %s" % (how, look(os.path.join(folder, name), how, rate)))
        except Exception as e: print("  %-8s FAILED %r" % (how, e))
        sys.stdout.flush()
    try: q = packets(os.path.join(folder, name)); q and print("  %-8s %s" % ("sound", q))
    except Exception as e: print("  sound    FAILED %r" % e)
