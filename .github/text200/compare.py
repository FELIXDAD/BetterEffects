import os,subprocess,sys,statistics,hashlib
from pathlib import Path
tmp=Path(sys.argv[1])
result=tmp/'result'
result.mkdir()
stats={}
control={}
cpu=min(os.sched_getaffinity(0))
with (result/'samples.tsv').open('w',buffering=1) as log:
    print('round\tversion\tmode\tphase\tsource_ms\traster_ms\tsource_hits\tshape_hits\tshape_misses\tbuilds\tallocs\tbytes',file=log)
    for i,version in enumerate(['old','new','new','old','old','new']):
        run=i//2+1
        images=tmp/f'frames-{version}'
        images.mkdir(exist_ok=True)
        s=subprocess.check_output(['taskset','-c',str(cpu),str(tmp/version),str(images)],text=True)
        print(run,version,s,flush=True)
        rows=[line.split('\t') for line in s.splitlines() if '\t' in line]
        assert len(rows)==4,rows
        for row in rows:
            mode,phase,a,b,*counter=row
            print(run,version,*row,file=log,sep='\t')
            stats.setdefault((mode,phase,version),[]).append((float(a),float(b),*map(int,counter)))
        for ext in ['keys','rgba']:
            files=list(images.glob('*.'+ext))
            assert len(files)==4
            for file in files:
                content=file.read_bytes()
                if file.name not in control:
                    control[file.name]=content
                assert control[file.name]==content, (run,version,file)
                file.unlink()
        for phase in ['first','next']:
            assert control['static-'+phase+'.rgba']!=control['animated-'+phase+'.rgba']
        assert control['animated-first.rgba']!=control['animated-next.rgba']
        assert control['static-first.rgba']==control['static-next.rgba']
with (result/'summary.txt').open('w') as f:
    for mode in ('static','animated'):
        for phase in ('first','next'):
            first,last=[stats[mode,phase,v] for v in ('old','new')]
            print(mode,phase,file=f)
            for k,label in enumerate('source_ms raster_ms source_hits shape_hits shape_misses builds allocs bytes'.split()):
                a,b=(statistics.median(c[k] for c in sample) for sample in (first,last))
                print(label,a,b,round(b-a,6),file=f)
    for name,pixels in sorted(control.items()):
        print(name,len(pixels),hashlib.sha256(pixels).hexdigest(),file=f)
print((result/'summary.txt').read_text())
