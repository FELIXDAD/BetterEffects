"""Validate the three paired 5090 runs. Input is a directory of old1.log through new3.log."""
from pathlib import Path
import math,re,sys,ast
from statistics import median
CASES=[(1920,1080,1),(3840,2160,1),(3840,2160,20)]
def read(rows):
    assert re.search(r'DEVICE .*5090.*Dx12.*DiscreteGpu',rows),'wrong adapter'
    assert 'test result: ok. 1 passed' in rows,'incomplete run'
    result={}
    for line in rows.splitlines():
        if line.startswith('RESULT '):
            _,w,h,n,first,m=line.split()
            key=tuple(map(int,[w,h,n]))
            assert key not in result and key in CASES,'unexpected case'
            samples=re.findall(rf'^SAMPLES {w} {h} {n} (\[.*\])$',rows,re.M)
            assert len(samples)==1,'missing samples'
            samples=ast.literal_eval(samples[0])
            assert len(samples)==60 and all(math.isfinite(x) and x>0 for x in samples)
            assert abs(float(m)-median(samples[5:]))<.000002 and abs(float(first)-samples[0])<.000002,'sample mismatch'
            stats=re.findall(rf'^STATS {w} {h} {n} (\d+ \d+ \d+)$',rows,re.M)
            assert len(stats)==1 and min(map(int,stats[0].split()))>0,'missing render work'
            result[key]=(float(first),float(m),stats[0])
    assert set(result)==set(CASES),'missing case'
    return result
def report(logs):
    slow=[]
    for case in CASES:
        assert len({log[case][2] for log in logs.values()})==1,'work changed'
        m=[]
        for side in ['old','new']:
            first,mid,_=zip(*(logs[side+str(i)][case] for i in [1,2,3]))
            m.append(median(mid))
            print(case,side,'first',first,'medians',mid,'median',m[-1])
        pct=(m[1]/m[0]-1)*100
        print(case,'delta %+.4f%%'%pct)
        if m[1]>1.01*m[0]:slow.append(case)
    return slow
if __name__=='__main__':
    folder=Path(sys.argv[1])
    logs={x:read((folder/(x+'.log')).read_text()) for x in ['old1','new1','new2','old2','old3','new3']}
    bad=report(logs)
    if bad:sys.exit(f'Escalate before proceeding: {bad}')
