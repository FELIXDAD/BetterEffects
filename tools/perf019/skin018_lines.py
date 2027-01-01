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

import re
def modules():
    mods=64
    while mods < 64+u32(dbi,24):
        i=u16(dbi,mods+34)
        symbols,c11,c13=unpack_from('<III',dbi,mods+36)
        mods=(dbi.index(0,dbi.index(0,mods+64)+1)+4)//4*4
        if i==65535 or not c13:continue
        yield i,stream(i)[symbols+c11:symbols+c11+c13]
def sections(b):
    pos=0
    while pos < len(b):
        tag,length=unpack_from('<II',b,pos)
        yield tag,b[pos+8:pos+length+8]
        pos+=8+(length+3)//4*4
def strings():
    for i in range(1,ns):
        if sizes[i]<12 or sizes[i]>50*1024**2:continue
        k=u32(directory,offsets[i])
        if u32(data,k*block)==0xeffeeffe:
            names=stream(i)
            return names[12:12+u32(names,8)]
names=strings()
def normalize(s):
    s=s.decode(errors='replace').replace('\\','/')
    m=re.search(r'(?:^|/)((?:crates/bae-[^/]+|apps/bae|vendor/loro-internal)/src/.*?\.rs)$',s)
    return m[1] if m else None
def lookup(data):
    result={}
    offset=0
    while offset<len(data):
        at=u32(data,offset)
        name=names[at:names.index(0,at)]
        result[offset]=normalize(name)
        offset+=(6+data[offset+4]+3)//4*4
    return result

selected={}
totals=collections.Counter()
for i,b in modules():
    keys={}
    for tag,d in sections(b):
        if tag==0xf4:keys=lookup(d)
    if not any(keys.values()):continue
    for tag,d in sections(b):
        if tag!=0xf2 or u16(d,4)!=1:continue
        start=u32(d,0)
        size=u32(d,8)
        offset=12
        events={}
        while offset<len(d):
            index,n,nbytes=unpack_from('<III',d,offset)
            path=keys.get(index)
            assert nbytes>=12+n*8
            for event in range(offset+12,offset+12+n*8,8):
                addr,line=unpack_from('<II',d,event)
                events[addr]=(path,line&0xffffff)
            offset+=nbytes
        assert offset==len(d)
        curr=collections.Counter()
        prev=size
        for addr,(path,line) in sorted(events.items(),reverse=True):
            if path and line and addr<prev:curr[(path,line)]+=prev-addr
            prev=addr
        if curr and (start not in selected or sum(curr.values())>sum(selected[start].values())):selected[start]=curr
for c in selected.values():totals.update(c)
print(len(selected),len(totals),sum(totals.values()))
with (p/'byline.tsv').open('w') as f:
    for (name,line),n in sorted(totals.items()):
        print(name,line,n,sep='\t',file=f)
