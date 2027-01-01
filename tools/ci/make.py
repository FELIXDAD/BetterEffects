"""Generate measurement signals in a temporary directory, never in the checkout."""
from pathlib import Path
import itertools, json, os, random, struct, subprocess, sys, zlib
try:
    import imageio_ffmpeg
    ffmpeg=imageio_ffmpeg.get_ffmpeg_exe()
except ImportError:
    ffmpeg="ffmpeg"
root=Path(sys.argv[1]).resolve()
root.mkdir(parents=True,exist_ok=True)
manifest=[]
def add(name,data,rate=44100,bits=16,ch=2,seconds=1):
    path=root/name
    if data is not None:
        path.write_bytes(data)
    if name.endswith(".flac"):
        with path.open("rb") as f: header=f.read(26)
        assert header[:4]==b"fLaC"
        word=int.from_bytes(header[18:26],"big")
        assert (word>>44,((word>>41)&7)+1,((word>>36)&31)+1)==(rate,ch,bits)
        assert (word&((1<<36)-1))==(0 if "unknown" in name else rate*seconds),name
    case=dict(name=name,rate=rate,bits=bits,channels=ch,seconds=seconds,bytes=path.stat().st_size)
    print(case,flush=True)
    manifest.append(case)

def signal(name,rate,bits,ch,seconds,args):
    layout={1:"mono",2:"stereo",6:"5.1"}[ch]
    # The first quarter is quiet, the rest 4x louder. Integer cycles per frame at 30 fps.
    levels=[0.375,0.1875,0.125,0.0625,0.09375,0.03125]
    samples="|".join(f"{levels[i]}*sin(2*PI*{(i+1)*300}*t)*(0.25+0.75*gte(t\\,0.25))" for i in range(ch))
    cmd=[ffmpeg,"-v","error","-nostdin","-f","lavfi","-i",f"aevalsrc={samples}:s={rate}:d={seconds}:c={layout}"]
    subprocess.run(cmd+args+[str(root/name)],check=True)
    add(name,None,rate,bits,ch,seconds)

for rate,bits,ch in itertools.product((44100,96000),(16,24),(1,2,6)):
    signal(f"f{rate}_{bits}_{ch}.flac",rate,bits,ch,1,["-c:a","flac","-sample_fmt",("s16" if bits==16 else "s32")])
for name,args in [("control.wav",["-c:a","pcm_s16le"]),("control.aiff",["-c:a","pcm_s16be"]),
                  ("sound.mp3",["-c:a","libmp3lame","-b:a","192k"]),("noxing.mp3",["-c:a","libmp3lame","-write_xing","0","-q:a","2"]),
                  ("control.m4a",["-c:a","aac","-b:a","192k"]),("control.aac",["-c:a","aac","-b:a","192k"])]:
    signal(name,44100,16,2,1,args)

def u32(x):return struct.pack(">I",x)
def png_chunk(tag,data):return u32(len(data))+tag+data+u32(zlib.crc32(tag+data))
def por(x):return struct.pack("<I",len(x))+x
def block(tag,data):return bytes([tag])+len(data).to_bytes(3,"big")+data
def unknown(data):return data[:21]+bytes([data[21]&240])+bytes(4)+data[26:]

src=(root/"f44100_16_2.flac").read_bytes()
assert src[4]==0 and src[42]==4
size=1024
rng=random.Random(67)
rgb=b"".join(b"\0"+rng.randbytes(3*size) for _ in range(size))
png=b"\x89PNG\r\n\x1a\n"+png_chunk(b"IHDR",u32(size)*2+bytes([8,2,0,0,0]))+png_chunk(b"IDAT",zlib.compress(rgb,1))+png_chunk(b"IEND",b"")
picture=u32(3)+u32(9)+b"image/png"+u32(0)+u32(size)*2+u32(24)+u32(0)+u32(len(png))+png
comment=por(b"Test")+struct.pack("<I",1)+por(b"COMMENT="+b"abcdef"*300000)
tail=src[46+int.from_bytes(src[43:46],"big"):]
add("cover.flac",src[:42]+block(6,picture)+src[42:])
add("tags.flac",src[:42]+block(4,comment)+tail)
add("truncated.flac",src[:-4096])
add("unknown.flac",unknown(src))
add("unknown_all.flac",unknown(src[:42])+block(4,comment)+block(6,picture)+tail)
for label,frames in [("wide",32768),("narrow",4096)]:
    path=label+".flac"
    signal(path,96000,24,6,1,["-c:a","flac","-sample_fmt","s32","-frame_size",str(frames)])
    add("unknown_"+path,unknown((root/path).read_bytes()),96000,24,6)
src=(root/"unknown_wide.flac").read_bytes()
add("unknown_unbounded.flac",src[:12]+bytes(6)+src[18:],96000,24,6)
if "short" not in sys.argv:
    signal("long.flac",44100,16,2,600,["-c:a","flac","-sample_fmt","s16","-compression_level","1"])
    add("unknown_long.flac",unknown((root/"long.flac").read_bytes()),seconds=600)
(root/"cases.json").write_text(json.dumps(manifest),encoding="utf-8")
