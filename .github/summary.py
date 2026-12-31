"""Cross-check frame evidence at the host boundary and after compositing."""
import re, json, statistics, sys
from pathlib import Path
src=Path(sys.argv[1])
rows=[]
for line in src.read_text(errors='replace').splitlines():
    if line.startswith("ASK "):
        _,res,frame,attempt=line.split()
        record=dict(res=res,frame=int(frame),attempt=int(attempt))
        rows.append(record)
    elif line.startswith("CACHE "):
        record.update(from_cache=line.split()[-1]=="true")
    elif line.startswith("CORE "):
        record.setdefault("core",[]).append(line)
    elif line.startswith("RAW "):
        raw=int(line.split()[1])
        record.update(raw=raw,output=line.split(' ',2)[2])
    elif line.startswith("REGION "):
        record.update(region=line[7:])
    elif line.startswith("INCOMPLETE "):
        record.update(retry=line)
    elif line.startswith("FRAME "):
        _,res,f,w,h,lit,peak,rest=line.split(' ',7)
        assert res==record['res'] and int(f)==record['frame']
        record.update(width=int(w),height=int(h),lit=int(lit),peak=float(peak),final=rest)
assert rows
src.with_suffix('.json').write_text(json.dumps(rows,indent=2))
for res in ['Half','Full','Third']:
    all_res=[r for r in rows if r['res']==res]
    if not all_res:continue
    frames=[r for r in all_res if 'lit' in r]
    raw=[r for r in all_res if 'raw' in r]
    complete=[r for r in frames if r['final'].endswith('false []')]
    missing=[r['frame'] for r in frames if not r['lit']]
    print(res,'frames',len(frames),'complete',len(complete),'raw',len(raw),'empty raw',[r['frame'] for r in raw if not r['raw']], 'empty final',missing,'incomplete',[r['frame'] for r in all_res if 'retry' in r])
    for key,source in (('raw',raw),('lit',frames),('peak',frames)):
        a=[r[key] for r in source]
        if a: print(key,'min/median/max',min(a),statistics.median(a),max(a))
    print('regions',sorted(set(r.get('region','no callback') for r in all_res))[:4])
    if res=='Half' and 'cancel' not in src.stem:
        assert [r['frame'] for r in frames]==list(range(121))
        assert all((r['width'],r['height'])==(960,540) for r in frames)
