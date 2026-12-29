"""scenes.py: the six scenes on this computer's graphics card against the Mac's result, cell by cell. The pictures come from the public DAVIS archive and stay here."""
import sys, os, json, zlib, base64, io, zipfile, urllib.request; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); from cut import *; import cut; from PIL import Image
print("adapter:", {k: v for k, v in cut.adapter.info.items() if k in ("device", "backend_type", "adapter_type")}); URL = "https://data.vision.ee.ethz.ch/csergi/share/davis/DAVIS-2017-trainval-Full-Resolution.zip"
def get(at, n): return urllib.request.urlopen(urllib.request.Request(URL, headers={"Range": "bytes=%d-%d" % (at, at + n - 1)}), timeout=40).read()
class Far(io.RawIOBase):
    def __init__(s): s.at = 0; s.size = int(urllib.request.urlopen(urllib.request.Request(URL, method="HEAD"), timeout=30).headers["Content-Length"])
    def seekable(s): return True
    def readable(s): return True
    def tell(s): return s.at
    def seek(s, o, w=0): s.at = o if w == 0 else s.at + o if w == 1 else s.size + o; return s.at
    def readinto(s, b):
        n = min(len(b), s.size - s.at)
        if n <= 0: return 0
        d = get(s.at, n); b[:len(d)] = d; s.at += len(d); return len(d)
z = zipfile.ZipFile(io.BufferedReader(Far(), 1 << 20)); mac = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "mac.json")))
def of(end, part): return z.read(min(n for n in z.namelist() if part in n and end in n and not n.endswith("/")))
for clip, r in mac.items():
    W, H = r["size"]; im = Image.open(io.BytesIO(of("/%s/" % clip, "/JPEGImages/"))).convert("RGB"); g = np.array(Image.open(io.BytesIO(of("/%s/" % clip, "/Annotations/"))).resize((W, H), Image.NEAREST)); g = (g if g.ndim == 2 else g[..., 0]) > 0; X = texture(np.array(im.resize((W, H), Image.BOX).convert("RGBA"))); s = [((a, b), (c, d), 3.25, FG) for a, b, c, d in r["strokes"]]; out = []
    for way, reach in (("old", "off"), ("new", ".2")):
        os.environ["REACH"] = reach; c = Cutter((W, H), source()); m = c.of(c.select(X, s)); there = np.unpackbits(np.frombuffer(zlib.decompress(base64.b64decode(r[way])), np.uint8))[:W * H].reshape(H, W).astype(bool); o = float((m & g).sum() / (m | g).sum()); out.append("%s: overlap %.4f, on the Mac %.4f, %d of %d cells differ" % (way, o, r[way + "_overlap"], (m != there).sum(), there.sum()))
    print("%-13s %s" % (clip, " | ".join(out))); sys.stdout.flush()
