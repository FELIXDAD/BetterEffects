"""Read real-clock samples. Never substitute frame.present() for a display event."""
from pathlib import Path
import collections, json, statistics, math, sys

def summary(pairs,fps,expected,hz):
    pairs=sorted(pairs.items())
    gaps=[b-a for (_,a),(_,b) in zip(pairs,pairs[1:])]
    if not gaps: return {'seen':len(pairs)}
    t=1000/fps+500/hz
    return dict(seen=len(pairs),missing=expected-len(pairs),gaps=len(gaps),
        p50=round(statistics.median(gaps),4),p95=round(sorted(gaps)[math.ceil(.95*len(gaps))-1],4),
        maximum=round(max(gaps),4),threshold=round(t,4),late=sum(x>t+1e-6 for x in gaps),
        over_41_67=sum(x>1000/24 for x in gaps),non_increasing=sum(x<=0 for x in gaps),
        missed_source_transitions=sum(j-i!=1 for (i,_),(j,_) in zip(pairs,pairs[1:])))
def read(path,fps):
    expected=6*fps
    records=[list(map(int,l.split())) for l in path.read_text().splitlines() if l.strip()]
    rate=next(a for kind,_,a,*_ in records if kind==6)
    hz=rate/1000 if rate else 60
    presents={a:(b,c/1e3,d/1e3,stamp/1e3,e/1e3) for kind,stamp,a,b,c,d,e in records if kind==1}
    sources={}; metal={}; dx={}; ids={}; errors=collections.Counter()
    for kind,stamp,a,b,c,d,e in records:
        if kind==2 and b>0: metal[a]=b/1e6
        if kind==3: ids[a]=b
        if kind==4 and a>0 and b>0: dx.setdefault(a,b)
        if kind==5: errors[hex(a & 0xffffffff)]+=1
    shown={}; prop=[]
    for id,(n,draw,sent,present,deadline) in sorted(presents.items()):
        if not (1<=n<=expected): continue
        sources.setdefault(n,[draw,sent,present,deadline])
        seen=metal.get(id)
        serial=ids.get(id)
        if serial in dx: seen=dx[serial]*1000/hz
        if seen is not None: shown[n]=min(shown.get(n,seen),seen)
        prop.append([id,n,draw,sent,present,deadline,serial,dx.get(serial),seen])
    result=dict(name=path.stem,rate=fps,hz=hz,hz_reported=bool(rate),redraws=len(presents),
        metal=len(metal),dx=len(dx),dx_errors=errors,
        display=summary(shown,fps,expected,hz),columns=['id','n','draw','send','returned','deadline','present_id','refresh','screen_ms'],
        frames=prop)
    for i,k in enumerate(['draw','send','returned']):
        result[k]=summary({n:cs[i] for n,cs in sources.items()},fps,expected,hz)
    path.with_suffix('.json').write_text(json.dumps(result,indent=2))
    print(path.stem,'Hz',hz,'draw',result['draw'],'screen',result['display'],'errors',dict(errors),flush=True)
    return result
if __name__=="__main__":
    for p in Path(sys.argv[1]).glob('*.tsv'): read(p,int(p.stem.split('-')[0]))
