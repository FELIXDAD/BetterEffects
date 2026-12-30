"""sizes.py <folder>…: are the bytes of the packets Windows gives those of the file's own table (stsz)? Picture and sound, the first 200."""
import os, struct, sys
here = os.path.dirname(os.path.abspath(__file__)); src = open(here + "/probe.py", encoding="utf8").read(); exec(compile(src[:src.index("\nfolder = os.path.abspath")], "probe.py", "exec"))
def kids(b):
    i=0
    while i+8<=len(b):
        n,k=struct.unpack_from(">I4s",b,i); h=8
        if n==1: n=struct.unpack_from(">Q",b,i+8)[0]; h=16
        if n==0: n=len(b)-i
        yield k,b[i+h:i+n]; i+=n
def f(b,*p):
    for q in p: b=next((v for k,v in kids(b) if k==q),None)
    return b
u=lambda b,i:struct.unpack_from(">I",b,i)[0]
def runs(t): return [u(t,12+8*i) for i in range(u(t,4)) for _ in range(u(t,8+8*i))]

def table(path, kind):
    moov = f(open(path, "rb").read(), b"moov"); t = next((v for k, v in kids(moov) if k == b"trak" and f(v, b"mdia", b"hdlr")[8:12] == kind), None)
    if t is None: return None
    z = f(t, b"mdia", b"minf", b"stbl", b"stsz"); s = u(z, 4); return [s] * u(z, 8) if s else [u(z, 12 + 4 * i) for i in range(u(z, 8))]
def given(path, stream):
    a, r = P(), P(); ok(plat.MFCreateAttributes(C.byref(a), 4), "attributes"); ok(rw.MFCreateSourceReaderFromURL(C.c_wchar_p(path), a, C.byref(r)), "open"); call(r, 4, [C.c_ulong, C.c_int], ALL, 0); call(r, 4, [C.c_ulong, C.c_int], stream, 1); out = []
    while len(out) < 200:
        at, flags, time, sample = C.c_ulong(), C.c_ulong(), C.c_longlong(), P(); call(r, 9, [C.c_ulong, C.c_ulong, P, P, P, P], stream, 0, C.byref(at), C.byref(flags), C.byref(time), C.byref(sample), what="ReadSample")
        if flags.value & 2: break
        if sample: n = C.c_ulong(); call(sample, 45, [P], C.byref(n), what="GetTotalLength"); out.append((n.value, time.value / 1e4)); release(sample)
    release(r); return out
for d in sys.argv[1:]:
    for name in sorted(os.listdir(d)):
        if not name.endswith((".mp4", ".mov")): continue
        for kind, stream in ((b"vide", VIDEO), (b"soun", AUDIO)):
            try:
                t = table(os.path.join(d, name), kind)
                if t is None: continue
                g = given(os.path.abspath(os.path.join(d, name)), stream); wrong = [(i, a, b[0]) for i, (a, b) in enumerate(zip(t, g)) if a != b[0]]; print("%-26s %s %d packets, in the table %d: %s; first ones %s" % (name, kind.decode(), len(g), len(t), "the same sizes" if not wrong else "%d OTHER SIZES (which, table, given) %s" % (len(wrong), wrong[:5]), " ".join("%d@%.0f" % v for v in g[:4])), flush=True)
            except Exception as e: print("%-26s %s FAILED %r" % (name, kind.decode(), e))
