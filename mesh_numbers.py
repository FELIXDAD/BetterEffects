"""Print only numeric mesh measurements. Process the single project in memory."""
import io
import json
import math
import struct
import urllib.request
import zipfile

def measure(blob):
    assert blob[:4] == b"RIFX" and blob[8:12] == b"Egg!"
    at, rows = 0, []
    while True:
        at = blob.find(b"aRbp",at)
        if at < 0: break
        at += 4
        if at+24 > len(blob): continue
        n,a,b = struct.unpack_from(">3I",blob,at)
        if not (1<a<=64 and 1<b<=64 and n==20+40*a*b and at+4+n<=len(blob)): continue
        vertices=[struct.unpack_from(">10f",blob,at+24+40*i) for i in range(a*b)]
        if not all(math.isfinite(x) and abs(x)<1000 for v in vertices for x in v): continue
        def deviation(w,h,vertical):
            errors=[]
            for i,(x,y,*_) in enumerate(vertices):
                c,r = divmod(i,h) if vertical else (i%w,i//w)
                errors.append(math.hypot(x-c/(w-1),y-r/(h-1)))
            return [round(sum(errors)/len(errors),6),sum(e<1e-5 for e in errors)]
        rows.append(dict(header=[a,b],length=n,unknown=list(struct.unpack_from(">3I",blob,at+12)),
                         error_and_exact=[deviation(w,h,v) for w,h in [(a,b),(b,a)] for v in (False,True)],
                         samples={i:[round(x,6) for x in vertices[i]] for i in (0,1,2,7,8,9,13,14,15,16,17,28,29,a*b-1) if i<a*b}))
    return rows

def project():
    with urllib.request.urlopen("https://github.com/user-attachments/files/37011913/default.zip", timeout=40) as r:
        data=r.read(1024*1024)
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        matches=[p for p in z.infolist() if p.filename.lower().endswith(".aep") and not p.filename.startswith("__MACOSX/")]
        assert len(matches)==1 and matches[0].file_size<64*1024*1024
        return measure(z.read(matches[0]))

rows=project()
assert rows
with open("metrics.json","w") as out: json.dump(rows,out)
print("mesh blocks",len(rows))
for item in rows[:25]: print(item["header"],item["error_and_exact"])
