from PIL import Image,ImageChops
from pathlib import Path
import numpy as np
import subprocess
for path in Path("samples").glob("*.rgba"):
    im=Image.frombytes("RGBa",(240,160),path.read_bytes()).convert("RGBA")
    im.save(path.with_suffix(".bae.png"))
    if path.stem=="unsupported":continue
    dest=path.with_suffix(".ref.png")
    subprocess.run(["rsvg-convert","-w","240","-h","160","-o",str(dest),str(path.with_suffix(".svg"))],check=True)
    ref=Image.open(dest).convert("RGBA")
    error=np.abs(np.asarray(im.convert("RGBa")).astype(int)-np.asarray(ref.convert("RGBa")).astype(int))
    print(path, "vs librsvg",error.mean(),error.max(),(error.max(axis=2)>5).sum(),"of",240*160)
