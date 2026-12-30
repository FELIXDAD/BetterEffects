from pathlib import Path
import ctypes
import os, sysconfig
deps = Path(sysconfig.get_paths()["purelib"]) / 'av.libs'
folder = Path(os.environ["BAE_HOME"]) / 'data/Decoders/ffmpeg/lib'
folder.mkdir(parents=True, exist_ok=True)
for codec, v in [('avutil',60),('avformat',62),('avcodec',62),('swresample',6)]:
    dll = next(deps.glob('lib'+codec+'*.so.'+str(v)+'.*'))
    (folder / f'lib{codec}.{v}.dylib').symlink_to(dll)
    ctypes.CDLL(str(folder / f'lib{codec}.{v}.dylib'))
    print(codec,v,"loaded")
