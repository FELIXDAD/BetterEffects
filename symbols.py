import re
from collections import defaultdict
groups=['import::svg','kurbo::svg','color::parse::','color::tag::','color::colorspace::','color::dynamic::','color::palette::','roxmltree::']
size=defaultdict(int)
for line in open('symbols.txt'):
    parts=line.split(maxsplit=3)
    if len(parts)!=4: continue
    for g in groups:
        if g in parts[3]:
            count=int(parts[1])
            size[g]+=count
            if count>300:
                print(count,parts[3][:190].strip())
            break
print(size)
