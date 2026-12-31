from pathlib import Path
import json,re,statistics
root = Path('output')
names = json.loads((root/'names.json').read_text())
rows = []
issues = []
def counts(raw):
    return dict(zip(names,json.loads(raw),strict=True))
for i, version in enumerate('before after after before before after'.split(),1):
    raw = (root/f'{i}-{version}.log').read_text()
    init = counts(re.search(r'^GPU_INIT (.*)$',raw,re.M)[1])
    tail = counts(re.search(r'^GPU_TAIL (.*)$',raw,re.M)[1])
    frames = [(int(t),counts(c)) for t,c in re.findall(r'^GPU_FRAME (\d+) (.*)$',raw,re.M)]
    assert len(frames)==30
    ts = [t/1000 for t,c in frames]
    calls = [c for t,c in frames]
    total = float(re.search(r'offscreen in ([\d.]+) ms',raw)[1])
    item = dict(version=version,order=i,total=total,first=ts[0],sum29=sum(ts[1:]),median29=statistics.median(ts[1:]),init=init,tail=tail,calls=calls)
    rows.append(item)
    print(i,version,'total/first/sum29/median29 ms', *(round(item[k],3) for k in ['total','first','sum29','median29']))
    for j,c in enumerate(calls):
        for k in ('effect_encode','draw','draw_rows','flush_part','wait_idle','wait_until_or_idle','poll_wait'):
            if c[k]: issues.append((i,j,k,c[k]))
        if c['queue_submit'] != 1: issues.append((i,j,'queue_submit',c['queue_submit']))
    if tail['wait_idle'] != 1 or tail['wait_until_or_idle'] != 1: issues.append((i,'tail',tail))
(root/'results.json').write_text(json.dumps(rows,indent=2))
for k in names:
    print(k,'init/first/remaining sum/wait',[(r['init'][k],r['calls'][0][k],sum(c[k] for c in r['calls'][1:]),r['tail'][k]) for r in rows])
    if 'create_' in k or k in ('queue_submit','device_poll','poll_wait','command_encoder_begin_compute_pass','command_encoder_begin_render_pass'):
        for i in [0,2,4]:
            diff = [j+1 for j,(a,b) in enumerate(zip(rows[i]['calls'],rows[i+1]['calls'])) if a[k]!=b[k]]
            if diff: issues.append((i+1,k,diff))
print('exceptions',issues)
assert not issues
