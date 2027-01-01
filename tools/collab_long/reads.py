"""Summarize only the fixture's local file reads, separately for both mounts."""
from bisect import bisect_right
from collections import Counter, defaultdict
from pathlib import Path
import mmap
import re
import struct
import sys

log = Path(sys.argv[1]).read_text(errors="replace")
times = [(int(t), name) for name, t in re.findall(r"TRACE (begin|cut|end) ns=(\d+)", log)]
print("MARKS", [k for _, k in times])
end = next((t for t, name in times if name == "end"), 2**64)
begin = next((t for t, name in times if name == "begin"), end)
cuts = [t for t, name in times if name == "cut"]
trace = open(sys.argv[2], "rb")
src = mmap.mmap(trace.fileno(),0,access=mmap.ACCESS_READ)
events = []
fmt = struct.Struct("<QQQQII")
pos = 0
while pos < len(src):
    t, off, n, payload, actor, length = fmt.unpack_from(src,pos)
    pos += fmt.size
    path = src[pos:pos+length].decode("utf8",errors="replace")
    pos += length
    if t <= end:
        events.append((t,actor,path,off,n,payload,pos))
    pos += payload
assert pos == len(src)
view = memoryview(src)
seen = defaultdict(list)
generation = {}
stats = defaultdict(Counter)
for t,actor,path,off,n,payload,pos in sorted(events):
    cut = bisect_right(cuts,t)
    phases = ["total","work" if t >= begin else "prep"]
    if cut:
        phases += ["after_first","cut_%02d" % cut]
    event = Counter(read=n, calls=1)
    if payload:
        assert payload == n
        event["logs"] = n
        if "/root/" in path:
            event["root"] = n
        key = actor,path
        # The first twelve bytes include the checksum of the generation header.
        if off == 0 and n >= 12:
            header = src[pos:pos+12]
            if key in generation and generation[key] != header:
                seen[key].clear()
                event["replaced"] = 1
            generation[key] = header
        spans = seen[key]
        finish = off+n
        new = []
        cursor = off
        for a,b,first,where in spans:
            if b <= off:
                continue
            if a >= finish:
                break
            lo,hi = max(a,off),min(b,finish)
            if cursor < lo:
                new.append((cursor,lo,cut,pos+cursor-off))
            x,y = where+lo-a,pos+lo-off
            same = view[x:x+hi-lo] == view[y:y+hi-lo]
            if same:
                event["repeat"] += hi-lo
                if first < cut:
                    event["before_cut"] += hi-lo
            else:
                event["changed_overlap"] += hi-lo
            cursor = hi
        if cursor < finish:
            new.append((cursor,finish,cut,pos+cursor-off))
        if new:
            spans.extend(new)
            spans.sort()
    for phase in phases:
        stats[actor,phase].update(event)
for (actor,phase),c in sorted(stats.items()):
    print("READS actor=%d phase=%s" % (actor,phase), *(f"{k}={c[k]}" for k in
            "read logs root repeat before_cut changed_overlap replaced calls".split()))
assert all(stats[i,"work"]["logs"]>0 for i in range(2))
assert len(cuts)==12 and end < 2**64
