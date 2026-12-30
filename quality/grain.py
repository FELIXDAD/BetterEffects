"""Original RGB chart at 25 fps. No image library needed."""
from pathlib import Path
import struct
import random
import zlib

def chunk(tag, data):
    return struct.pack('>I',len(data))+tag+data+struct.pack('>I',zlib.crc32(tag+data))

def generate(folder):
    folder.mkdir(exist_ok=True)
    seed=random.Random(3362)
    w,h=1920,1080
    ramp=bytes(8+x*56//w for x in range(w))
    bright=bytes(x*256//w for x in range(w))
    def rgb(row):
        return b'\0'+b''.join(bytes([p])*3 for p in row)
    shades=rgb(ramp)*180+rgb(bright)*180
    # Noise around 48 evenly spaced luminances. Three symmetric scales.
    noise=[[bytes(base+((n&15)+(n>>4)-15)*scale//8 for n in range(256))
            for base in range(16,208,4)] for scale in [2,5,8]]
    colors=[(16,32,48),(36,48,64),(48,96,164),(152,96,48),(184,144,72),(48,164,92)]
    blocks=b''.join(bytes(c)*320 for c in colors)
    header=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>2I5B',w,h,8,2,0,0,0))
    for f in range(50):
        data=bytearray(shades)
        for table in noise:
            for y in range(180):
                row=b''.join(seed.randbytes(40).translate(t) for t in table)
                data.append(0)
                triples=bytearray(3*w)
                triples[0::3]=triples[1::3]=triples[2::3]=row
                data.extend(triples)
        start=f*7*3
        data.extend((b'\0'+blocks[start:]+blocks[:start])*180)
        png=header+chunk(b'IDAT',zlib.compress(data,1))+chunk(b'IEND',b'')
        (folder/f'grain-{f:04d}.png').write_bytes(png)
if __name__=="__main__":
    generate(Path('source'))
