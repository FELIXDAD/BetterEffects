import struct, zlib, subprocess, pathlib
def chunk(tag, data):
    return struct.pack('>I',len(data))+tag+data+struct.pack('>I',zlib.crc32(tag+data))
w,h=96,64
colors=[(224,32,32),(24,192,32),(32,64,224),(224,192,32)]
rows=b''.join(b'\x00'+bytes(v for x in range(w) for v in colors[(y>=32)*2+(x>=48)]) for y in range(h))
pathlib.Path('source.png').write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>2I5B',w,h,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(rows))+chunk(b'IEND',b''))
def sips(*args):
    subprocess.run(['sips',*args],check=True,stdout=subprocess.DEVNULL)
sips('-e','/System/Library/ColorSync/Profiles/Display P3.icc','source.png','--out','p3.png')
for i in range(1,9):
    exif=b'II*\0'+struct.pack('<IHHHIH6x',8,1,274,3,1,i)
    png=pathlib.Path('p3.png').read_bytes()
    pathlib.Path('tag.png').write_bytes(png[:33]+chunk(b'eXIf',exif)+png[33:])
    sips('-s','format','heic','-s','formatOptions','best','tag.png','--out',f'{i}.heic')
sips('-s','format','jpeg','-s','formatOptions','best','1.heic','--out','same.jpg')

for n, w, h in [(12,4000,3000),(48,8000,6000)]:
    sips('-z',str(h),str(w),'p3.png','--out','large.png')
    png=pathlib.Path('large.png').read_bytes()
    exif=b'II*\0'+struct.pack('<IHHHIH6x',8,1,274,3,1,6)
    pathlib.Path('large.png').write_bytes(png[:33]+chunk(b'eXIf',exif)+png[33:])
    sips('-s','format','heic','-s','formatOptions','80','large.png','--out',f'{n}MP.heic')
    pathlib.Path('large.png').unlink()
for path in sorted(pathlib.Path(".").glob("*.heic")):
    d=path.read_bytes()
    ident = int(path.stem) if path.stem.isdigit() else 6
    pos=d.rindex(b'Exif')+6
    assert d[pos:pos+4]==b'MM\x00*'
    assert int.from_bytes(d[pos+18:pos+20],"big")==ident
    rot=d[d.index(b'irot')+4]
    mir=d[d.index(b'imir')+4] if b'imir' in d else None
    print(path, 'EXIF',ident,'irot',rot,'imir',mir)
