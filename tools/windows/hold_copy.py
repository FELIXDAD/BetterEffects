"""Measure display timestamps from a real Windows Space preview, no time scripting."""
from seal_ui import Desktop,U
from pathlib import Path
import sys,re,os,json,time,traceback,tempfile
assert sys.platform=='win32' and os.environ.get('GITHUB_ACTIONS')=='true'

def run(root,exe,case,ver):
    home=root/case
    (home/'Documents').mkdir(parents=True)
    os.environ['HOME']=str(home)
    out=Path('results',ver+'-'+case).resolve()
    d=Desktop(exe,out)
    (d.home/'config/preferences.json').write_text(json.dumps({'kind':'bae-preferences','version':1,'data':{'previews.cache_frames_when_idle':False,'memory_cpu.performance_level_asked':True}}))
    try:
        d.open()
        d.key('Esc')
        if d.find('^New project$'):d.tap('^New project$')
        print(d.js('var c=app.project.items.addComp("Play",640,360,1,5,24);var bg=c.layers.addSolid([0,0,0.8],"Sky",640,360,1,5);bg.selected=false;var l=c.layers.addSolid([1,0,0],"Block",70,70,1,5);l.transform.position.setValueAtTime(0,[65,180]);l.transform.position.setValueAtTime(5,[575,180]);l.selected=false;c.openInViewer();c.time;'))
        time.sleep(1.5)
        d.key('Ctrl+J')
        time.sleep(1)
        log=out/'bae.txt'
        with log.open('rb') as txt:
            offset=txt.seek(0,2)
            start=time.monotonic()
            d.key('Space')
            last=turns=0
            shown=[]
            flags=[]
            while time.monotonic()-start<70:
                chunk=txt.read().decode(errors='replace')
                for stamp in re.findall(r'shows ([0-9.]+) s',chunk):
                    i=round(float(stamp)*24)
                    if last-i>80:turns+=1
                    last=i
                    shown.append(i)
                if not turns and not flags and last>=32:
                    flags.append([last,txt.tell()])
                    if case=='resolution':
                        d.key('Ctrl+Shift+J')
                        d.shot('half')
                        d.key('Ctrl+J')
                    elif case=='focus':
                        import tkinter
                        w=tkinter.Tk()
                        w.geometry('100x100+0+0')
                        w.update()
                        w.focus_force()
                        w.update()
                        flags.append(['away',U.GetForegroundWindow()!=d.app.window])
                        time.sleep(.65)
                        w.destroy()
                        d.app.front()
                        flags.append(['back',U.GetForegroundWindow()==d.app.window])
                    elif case=='panel':
                        d.click((145,94))
                        time.sleep(.6)
                        d.click((49,94))
                    flags.append([txt.tell(),round(time.monotonic()-start,3)])
                if turns>=2: break
                time.sleep(.016)
            print(ver,case,turns,len(shown),flags,flush=True)
            data={'offset':offset,'turns':turns,'shown':shown,'flags':flags}
            (out/'lap.json').write_text(json.dumps(data))
            d.key('Space')
            d.shot('after')
            assert turns>=2
    finally:
        d.stop()

with tempfile.TemporaryDirectory() as tmp:
    failed=0
    for case in ('plain','resolution','focus','panel'):
        try:
            run(Path(tmp),Path(sys.argv[1]).resolve(),case,sys.argv[2])
        except Exception:
            failed+=1
            traceback.print_exc()
    assert not failed
