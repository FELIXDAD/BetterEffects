"""First window and template time, only loopback and an isolated runner profile."""
import ctypes as C, json, os, sys, time, subprocess, re
from pathlib import Path
from PIL import ImageGrab
exe=Path(sys.argv[1]).resolve()
out=Path('result').resolve()
k=C.WinDLL('kernel32',use_last_error=True)
dd=k.DefineDosDeviceW
dd.argtypes=[C.c_uint,C.c_wchar_p,C.c_wchar_p]
target=r"\Device\Mup\localhost\BAE_MissingShare_13754"
drive=next(x+":" for x in 'ZYXWVUT' if not k.QueryDosDeviceW(x+":",C.create_unicode_buffer(512),512))
if not dd(1|8,drive,target): raise C.WinError(C.get_last_error())
try:
    missing=drive+r"\template.aep"
    started=time.monotonic()
    try: Path(missing).stat()
    except OSError as e: print("loopback alias",drive,"stat",e.winerror,"elapsed",time.monotonic()-started)
    else: raise RuntimeError("expected an absent share")
    (out/'Invalid.aet').write_bytes(b'unreadable template')
    failed=[]
    for label,filename in [('disconnected',missing),('held',str(out/'Slow.aep')),('unreadable',str(out/'Invalid.aet')),('recent',None)]:
        profile=out/label
        (profile/'config').mkdir(parents=True)
        (profile/'state').mkdir()
        (profile/'state'/'window.json').write_text(json.dumps({'kind':'bae-window-state','version':1,'data':{'size':[1300,780],'position':[70,60]}}))
        settings={'appearance.language':('zh-CN' if label=='unreadable' else 'en'),'startup_repair.show_system_compatibility_issues':False,'startup_repair.enable_home_screen':not filename,'previews.cache_frames_when_idle':False}
        if filename:
            settings.update({'project.new_project_loads_template':True,'project.project_template':filename})
        else:
            (profile/'state'/'recent-projects.json').write_text(json.dumps([{'path':missing,'opened':1}]))
        prefs=profile/'config'/'preferences.json'
        prefs.write_text(json.dumps({'kind':'bae-preferences','version':1,'data':settings}))
        log=out/(label+'.txt')
        start=time.monotonic()
        with log.open('wb') as stream:
            p=subprocess.Popen([str(exe),"--log","info"],env={**os.environ,'BAE_HOME':str(profile),'HOME':str(profile)},stdout=stream,stderr=subprocess.STDOUT)
            try:
                due=start+145
                seen=None
                while time.monotonic()<due and p.poll() is None:
                    text=log.read_text(errors='replace')
                    if 'PROBE first' in text and seen is None:
                        seen=time.monotonic()
                    if seen and time.monotonic()-seen>0.6:
                        if not (out/(label+'.png')).exists():
                            ImageGrab.grab().save(out/(label+'.png'))
                        if time.monotonic()-seen>5.5 or 'PROBE notice' in text: break
                    time.sleep(.15)
                time.sleep(.4)
                ImageGrab.grab().save(out/(label+'-after.png'))
                records=[l for l in log.read_text(errors='replace').splitlines() if 'PROBE ' in l]
                print(label,records[:12],flush=True)
                if not seen or filename and not any('PROBE notice' in l for l in records):
                    failed.append(label)
                if filename:
                    def at(step):
                        return next((int(m.group(1)) for l in records if (m:=re.search('PROBE '+step+r' \S+ (\d+)ms',l))),None)
                    if not any('PROBE visible' in l for l in records): failed.append('status bar '+label)
                    if any('PROBE reading main' in l for l in records): failed.append('synchronous')
                    if None in [at('first'),at('reading'),at('notice')]: failed.append('timing '+label)
                    elif at('first')>at('reading') or at('notice')-at('reading')>3800: failed.append('slow '+label)
                    elif label=='held' and at('notice')-at('reading')<2850: failed.append('early timeout')
                elif any('PROBE recent main' in l for l in records) or not any('PROBE recent bae-recent' in l for l in records):
                    failed.append('recent worker')
                if filename and json.loads(prefs.read_text())['data'].get('project.project_template')!=filename: failed.append('settings changed')
            finally:
                p.kill()
                p.wait()
    assert not failed,failed
finally:
    if not dd(1|2|4|8,drive,target): raise C.WinError(C.get_last_error())
