from pathlib import Path
import ctypes
import os, sysconfig
from PIL import Image
deps = Path(sysconfig.get_paths()["purelib"]) / 'av.libs'
folder = Path(os.environ["BAE_HOME"]) / 'data/Decoders/ffmpeg/lib'
folder.mkdir(parents=True, exist_ok=True)
for codec, v in [('avutil',60),('avformat',62),('avcodec',62),('swresample',6)]:
    dll = next(deps.glob('lib'+codec+'*.so.'+str(v)+'.*'))
    (folder / f'lib{codec}.{v}.dylib').symlink_to(dll)
    ctypes.CDLL(str(folder / f'lib{codec}.{v}.dylib'))
    print(codec,v,"loaded")
im = Image.new("RGB",(32,24))
for y in range(im.height):
    for x in range(im.width):
        n = 20 + 48*(x//8) + 10*(y//8)
        im.putpixel((x,y),(n,n,n))
im.save("still.avif",quality=100,subsampling="4:4:4")
Path("rgb.raw").write_bytes(Image.open("still.avif").convert("RGB").tobytes())
