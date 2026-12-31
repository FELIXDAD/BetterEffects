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
        time.sleep(2 if kind=='solid' else 5)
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
    exe=Path(sys.argv[1]).resolve()
    old=earlier(root)
    tests=[('13fxB',old),('fixedfxB',exe),('fixedfxC',exe),('13fxC',old)]
    failed=False
    for name,binary in tests:
        os.environ['HOME']=str(root/name)
        (root/name/'Documents').mkdir(parents=True)
        try:
            run(binary,Path('results',name).resolve(),'fx',None)
        except Exception:
            failed=True
            traceback.print_exc()
    sys.exit(failed)
