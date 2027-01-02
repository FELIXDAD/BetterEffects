from pathlib import Path
from struct import unpack_from
import sys, mmap, collections
p=Path(sys.argv[1])
file=Path(sys.argv[2]).open('rb')
data=mmap.mmap(file.fileno(),0,access=mmap.ACCESS_READ)
def u32(b,i):return unpack_from('<I',b,i)[0]
def u16(b,i):return unpack_from('<H',b,i)[0]
def blocks(n):return (n+block-1)//block if n!=0xffffffff else 0
def read(n,idx,offset):
    return b''.join(data[x*block:(x+1)*block] for x in unpack_from('<%dI'%blocks(n),idx,offset))[:n]
block,_,count,dsize,_,idx=unpack_from('<6I',data,32)
directory=read(dsize,data,idx*block)
ns=u32(directory,0)
sizes=unpack_from('<%dI'%ns,directory,4)
pos=4*(ns+1)
offsets=[]
for n in sizes:offsets.append(pos);pos+=4*blocks(n)
def stream(i):return read(sizes[i],directory,offsets[i])
dbi=stream(3)
def records(b,offset=0):
    while offset<len(b):
        size,what=unpack_from('<HH',b,offset)
        if not size:break
        end=offset+size+2
        yield what,b[offset:end]
        offset=end
mods=64
n=collections.Counter()
priv=collections.defaultdict(list)
while mods < 64+u32(dbi,24):
    i=u16(dbi,mods+34)
    length=u32(dbi,mods+36)
    name=dbi[mods+64:dbi.index(0,mods+64)]
    mods=(dbi.index(0, dbi.index(0, mods+64)+1)+4)//4*4
    if i == 65535:continue
    for tag,row in records(stream(i)[:length],4):
        n[tag]+=1
        if tag in (0x110f,0x1110,0x1146,0x1147) and u16(row,36)==1:
            priv[u32(row,32)].append((u32(row,16),row[39:].split(b'\0')[0].decode('utf-8','replace')))
import hashlib
exe = Path(sys.argv[2]).with_suffix('.exe').read_bytes()
import re
guid = stream(1)[12:28]
assert any(exe[m.end():m.end()+16] == guid for m in re.finditer(b'RSDS', exe))
coff = u32(exe, 0x3c) + 4
text = coff + 20 + u16(exe, coff+16)
length = u32(exe, text+8)
start = u32(exe, text+20)
assert exe[text:text+5] == b'.text' and len(priv) > 10000
with (p/'pdb-code.tsv').open('w', encoding='utf-8') as out:
    for address, names in sorted(priv.items()):
        size, name = max(names)
        assert address + size <= length
        code = exe[start+address:start+address+size]
        print(size, address, hashlib.sha256(code).hexdigest(), name, sep='\t', file=out)
print('functions', len(priv), 'code section', length)
