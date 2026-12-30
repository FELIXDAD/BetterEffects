import os, sysconfig, shutil
from pathlib import Path
src=Path(sysconfig.get_paths()["purelib"])/"av.libs"
out=Path(os.environ["BAE_HOME"])/"data/Decoders/ffmpeg/bin"
out.mkdir(parents=True,exist_ok=True)
for path in src.glob("*.dll"):
    shutil.copyfile(path,out/path.name)
    print(path.name)
for name,v in {"avcodec":62,"avformat":62,"avutil":60,"swresample":6}.items():
    path=next(src.glob(f"{name}*.dll"))
    shutil.copyfile(path,out/f"{name}-{v}.dll")
