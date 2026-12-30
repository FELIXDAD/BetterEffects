import av, os, struct, subprocess
from pathlib import Path
import numpy as np
from PIL import Image
os.chdir(os.environ["FILM_DIR"])
def reference(n):
    return np.array([[[x*255//10, y*255//7, n*37] for x in range(11)] for y in range(8)])
def compare(name, got, ref, limit=0):
    delta=np.abs(got.astype(int)-ref).max()
    print(name,got.shape,"max",delta,flush=True)
    assert got.shape==ref.shape and delta<=limit
compare("PSD", np.asarray(Image.open("frame.psd").convert("RGB")),reference(3))
with av.open("frame.avi") as c:
    print("AVI", c.streams.video[0].average_rate, c.streams.video[0].frames)
    assert str(c.streams.video[0].average_rate)=="24000/1001"
    frames=list(c.decode(video=0))
    assert len(frames)==7
    for i,f in enumerate(frames):compare(f"AVI {i}",f.to_ndarray(format="rgb24"),reference(i))
data=Path("frame.avi").read_bytes()
assert data.count(b"AVIX")==3 and data.count(b"ix00")==4
u32=lambda at:struct.unpack_from("<I",data,at)[0]
assert u32(data.index(b"dmlh")+8)==7
start=data.index(b"indx")
assert u32(start+12)==4
for i in range(4):
    pos,size,dur=struct.unpack_from("<QII",data,start+32+i*16)
    assert data[pos:pos+4]==b"ix00" and size==u32(pos+4)+8 and dur==u32(pos+12)
    base=struct.unpack_from("<Q",data,pos+20)[0]
    for j in range(dur):
        chunk=base+u32(pos+32+j*8)-8
        assert data[chunk:chunk+4]==b"00db" and u32(chunk+4)==288
with av.open("pcm.avi") as c:
    frames=list(c.decode(video=0))
    assert len(frames)==7
    for i,f in enumerate(frames):compare(f"PCM AVI {i}",f.to_ndarray(format="rgb24"),reference(i))
with av.open("pcm.avi") as c:
    pcm=np.concatenate([f.to_ndarray().reshape(-1,2) for f in c.decode(audio=0)])
    compare("stereo PCM",pcm,np.tile([16384,-16384],(7*2002,1)))
data=Path("pcm.avi").read_bytes()
assert data.count(b"AVIX")==3 and data.count(b"ix01")==4
for ext in ["dpx","cin"]:
    codes=(reference(3)*1023+127)//255
    words=np.fromfile(f"frame.{ext}",dtype=">u4",offset=2048).reshape((8,11))
    compare(ext+" code",np.stack([(words>>n)&1023 for n in (22,12,2)],axis=-1),codes)
    raw=subprocess.check_output(["convert","frame."+ext,"-set","colorspace","sRGB","-depth","16","-endian","LSB","rgb:-"])
    compare(ext+" ImageMagick",np.frombuffer(raw,dtype="<u2").reshape(8,11,3),(codes*65535+511)//1023,1)
