from pathlib import Path
import struct,hashlib
for suffix in ("dpx","cin"):
    data=Path(f"ae-test/chart.{suffix}").read_bytes()
    pixels=data[struct.unpack_from(">I",data,4)[0]:]
    digest=hashlib.sha256(pixels).hexdigest()
    for x in (32,96,160,224):
        v=struct.unpack_from(">I",pixels,(256*32+x)*4)[0]
        print(suffix,x,[(v>>i)&1023 for i in [22,12,2]])
    print(suffix,digest,flush=True)
    assert len(pixels)==65536 and digest=="9552d6b82294174e63d16a38265b7e1bff4cb5958cdbf18d311dab697db26680"
