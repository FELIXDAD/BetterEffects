from scrub_rc import *
from scrub_inputs import scene,make,plugin
import subprocess
def run(exe,out,kind,clip):
    d=Desktop(exe,out)
    try:
        d.open()
        d.key("Esc")
        if d.find("^New project$"): d.tap("^New project$")
        script=scene(kind,clip)
        if kind=='green':
            script=script.replace('12,30','12,5')
        print(kind,d.js(script))
        time.sleep(24 if os.environ.get('WARM') else 2)
        if kind=='green':
            d.key("Space")
            time.sleep(13)
            d.key("Space")
            time.sleep(2)
        rect=d.box('^Time Ruler$')
        logfile=out/'bae.txt'
        before=logfile.read_text(errors='replace')
        drag(d,out,rect)
        after=logfile.read_text(errors='replace')[len(before):]
        final=float(d.js("app.project.activeItem.time"))
        a=[json.loads(line) for line in (out/'scan.jsonl').read_text().splitlines()]
        changed=[j['t'] for i,j in zip(a,a[1:]) if j['red'] is not None and j['red']!=i['red'] and j['t']<j['release']]
        result=dict(changes=len(changed),end=final,rendered=after.count('rendered '),shows=after.count('shows '),started_at=len(before))
        print(kind,result)
        (out/'summary.txt').write_text(json.dumps(result))
        assert final>8 and changed
        if kind=='green':
            assert 'scrub spans [TimeRange' in before and 'rendered ' not in after
    finally:
        d.stop()

with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    exe=unpack(next(Path('package').rglob('BAE-0.2.14-x86_64-windows.zip')).resolve(),root/'now')
    clip=make(root) if MAC else None
    tests=[('solid',exe),('video',exe),('green',exe),('fx',exe),('plugin',exe)] if MAC else [('solid',exe)]
    if MAC:
        try:
            cand,=Path('package').rglob("BAE-0.2.14-"+OLD[0])
            assert hashlib.sha256(cand.read_bytes()).hexdigest()=="903452d3f80fce93ff177efda17d147eac4c62bc1c0361baea6eb3daf54bd474"
            old,rc=earlier(root),unpack(cand.resolve(),root/'rc')
            tests[2:2]=[('13videoA',old),('14videoA',rc),('14videoB',rc),('13videoB',old),('videoB',exe),('videoC',exe)]
        except Exception:
            traceback.print_exc()
    failed=False
    for name,binary in tests:
        kind='video' if 'video' in name else name
        os.environ['HOME']=str(root/name)
        (root/name/'Documents').mkdir(parents=True)
        try:
            if kind=='plugin':
                plugin(root)
            run(binary,Path('results',name).resolve(),kind,clip)
            if kind=='plugin': print('plugin calls',(root/'count').stat().st_size)
        except Exception:
            failed=True
            traceback.print_exc()
    sys.exit(failed)
