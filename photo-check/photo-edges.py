from pathlib import Path
from PIL import Image,ImageChops
from statistics import mean

# Bring the oriented pixels back to sensor coordinates without interpolation.
def source(platform,n):
    im=Image.open(Path(platform)/f"{n}.png").convert("RGB")
    t=Image.Transpose
    transform=[None,t.FLIP_LEFT_RIGHT,t.ROTATE_180,t.FLIP_TOP_BOTTOM,t.TRANSPOSE,t.ROTATE_90,t.TRANSVERSE,t.ROTATE_270][n-1]
    result=im if transform is None else im.transpose(transform)
    assert result.size==(96,64)
    return result

def report(label,a,b):
    diff=ImageChops.difference(a,b)
    grid=diff.load()
    flat=[]
    overall=[]
    far=[]
    for y in range(64):
        for x in range(96):
            d=min(abs(x-47.5),abs(y-31.5))
            v=grid[x,y]
            overall.extend(v)
            if d>4: flat.extend(v)
            if max(v)>24: far.append(d)
    print(label,"all",max(overall),round(mean(overall),3),"flat",max(flat),round(mean(flat),3),"pixels >24",len(far),"distance",max(far,default=0))
for i in range(1,9):
    mac=source("mac",i)
    report(f"mac {i} vs mac 1",mac,source("mac",1))
    if Path("win").exists():
        win=source("win",i)
        report(f"win {i} vs win 1",win,source("win",1))
        report(f"win {i} vs mac {i}",win,mac)
        report(f"win {i} vs mac 1",win,source("mac",1))
    if i in (1,2):
        print("mac",i,"cross section", [mac.getpixel((x,15)) for x in range(44,52)])
        if Path("win").exists(): print("win",i,"cross section", [win.getpixel((x,15)) for x in range(44,52)])
