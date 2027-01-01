"""Use only this disposable runner's BAE process and its own UI elements."""
from pathlib import Path
import atexit,json,os,re,subprocess as sp,sys,time,traceback
assert os.environ.get('GITHUB_ACTIONS')=='true' and sys.platform=='darwin'
work=Path('scan-case').resolve()
home=work/'home'
out=Path('evidence').resolve()
out.mkdir(exist_ok=True)
exe=Path('target/debug/bae').resolve()
user=work/'client'
(user/'Documents').mkdir(parents=True,exist_ok=True)
def switch(stage):
    sp.run([sys.executable,'flow.py','switch',work,stage],check=True)
def stop(p):
    if p.poll() is None:p.terminate()
    try:p.wait(5)
    except sp.TimeoutExpired:p.kill()
def mt(*args):
    return sp.check_output(['./mt',*map(str,args)],env=dict(os.environ, MT_PID=str(app.pid)),text=True,timeout=22).strip()
def until(get,wait=15):
    end=time.monotonic()+wait
    while time.monotonic()<end:
        assert app.poll() is None, f'host exited {app.returncode}'
        res=get()
        if res:return res
        time.sleep(.28)
    return None
def ax():
    return json.loads(mt('ax',app.pid) or '[]')
def shot(name):
    sp.run(['screencapture','-x',out/(name+'.png')],check=False)
    (out/(name+'.json')).write_text(json.dumps(ax(),indent=1))
def find(pat):
    for role,t,d,v,x,y,w,h,enabled in ax():
        if w>0 and h>0 and any(re.fullmatch(pat,z.strip(),re.I) for z in [t,d,v]):
            return (x+w/2,y+h/2)
def see(pat,wait=12):
    b=until(lambda:find(pat),wait)
    assert b,'no visible item '+pat
    return b
def click(pat,right=False,wait=12):
    p=see(pat,wait)
    mt('rclick' if right else 'click',*p)
    print('clicked',pat,p,flush=True)
    time.sleep(.7)
def menu(*path):
    action=sp.run(['./mbar',str(app.pid),*path],capture_output=True,text=True,timeout=12,env=dict(os.environ,BAE_WALK_EXE=str(exe)))
    assert action.stdout.startswith('ok 0'),action.stdout[:400]
    time.sleep(1)
def start(n):
    global app
    app=sp.Popen([exe,'--log','info'],stdout=open(out/f'host-{n}.log','w'),stderr=sp.STDOUT,
        env={k:v for k,v in dict(PATH=os.environ['PATH'],HOME=str(user),BAE_HOME=str(home),BAE_LANG='en',TMPDIR=os.environ['TMPDIR']).items()})
    atexit.register(stop,app)
    assert until(lambda:any(w['at'][2]>500 for w in json.loads(mt('windows',app.pid))),55)
    mt('front',app.pid)
    ax()
    time.sleep(3)
    shot(f'{n}-launch')
def close_market():
    if find('All Plug-ins|Check Now|Check for Updates|From After Effects'):
        mt('key',13,'c')
        time.sleep(.9)
def market():
    if not find('All Plug-ins|Check Now|Check for Updates|From After Effects'):
        menu('Window','Plug-in Market')
    see('All Plug-ins|Installed|From After Effects')
def installed():
    market()
    if not find('From After Effects'):click('Installed')
def scan():
    installed()
    click('From After Effects')
def save_quit():
    mt('terminate',app.pid)
    app.wait(30)
from pathlib import Path
import os,json,shutil,hashlib
# The injected helpers are shared with the main workflow and target only this process.
suite=work/'ae'/'Scripts'
settings=home/'config/preferences.json'
def folder(path):
    d=json.loads(settings.read_text())
    d['data']['folders.added']=str(path.resolve())
    settings.write_text(json.dumps(d,indent=2))
def contents():
    return {f.relative_to(work).as_posix():hashlib.sha256(f.read_bytes()).hexdigest() for root in (suite,home/'data/CEP/extensions/market-compass') for f in root.rglob('*') if f.is_file()}
def check_menu(path,present):
    labels=sp.run(['./mbar',str(app.pid),*path[:-1],'XX-sentinel-XX'],capture_output=True,env={**os.environ,'BAE_WALK_EXE':str(exe)},text=True,timeout=10).stdout
    assert 'there: ' in labels and ((path[-1] in labels)==present),(path,labels[:750])
def matches(pat):
    return sorted([(y+h/2,x+w/2) for _,t,d,v,x,y,w,h,_ in ax() if w>0 and h>0 and any(re.fullmatch(pat,z.strip(),re.I) for z in [t,d,v])])
def remove(name,total):
    before=matches('Uninstall '+name)
    assert len(before)==total,(name,before,[v[:4] for v in ax() if "Uninstall" in str(v)])
    y,x=before[0]
    mt('click',x,y)
    click('Remove from BAE')
    assert until(lambda:len(matches('Uninstall '+name))==total-1)
def removed():
    if not find('Restore Market .*'): click('Removed')
    assert until(lambda:len(matches('Restore Market Compass.*'))==2 and len(matches('Restore Market Beacon.*'))==1)
    assert not find('Uninstall Market (Compass|Beacon).*')
script=['Window','Market Compass.jsx']
cep=['Window','Extensions','Market Beacon']
def use(tag):
    menu(*script)
    click('Compass 0')
    see('Compass 1')
    shot(tag+'-script')
    menu(*cep)
    if until(lambda: find("Beacon 0"),6):
        click('Beacon 0')
        see('Beacon 1')
    else:
        shot(tag+'-webview')
        print('UNVERIFIED WebView button',tag,'AX labels',[v[:4] for v in ax() if any('Beacon' in str(text) for text in v[:4])],flush=True)
        incomplete.append(tag)
    shot(tag+'-cep')
def run():
    expected=contents()
    assert len(expected)>=5
    folder(suite)
    start('ae1')
    use('ae-before')
    scan()
    shot('ae-scanned')
    remove('Market Compass.*',2)
    close_market()
    check_menu(script,True)
    check_menu(cep,True)
    scan()
    remove('Market Compass.*',1)
    remove('Market Beacon.*',1)
    removed()
    shot('ae-removed')
    click('Search Again')
    time.sleep(2)
    removed()
    close_market()
    assert not find('Compass 1|Beacon 1|Market Compass|Market Beacon')
    check_menu(script,False)
    check_menu(cep,False)
    save_quit()
    moved=work/'alternative/Scripts'
    shutil.copytree(suite,moved)
    folder(moved)
    start('ae2')
    scan()
    removed()
    shot('ae-restart')
    for name in ('Compass','Compass','Beacon'):
        click('Restore Market '+name+'.*')
        time.sleep(1)
    assert len(matches('Uninstall Market Compass.*'))==2 and len(matches('Uninstall Market Beacon.*'))==1
    shot('ae-restored')
    close_market()
    use('ae-after')
    save_quit()
    assert expected==contents()
    print('Verified menus and source integrity after rescan, restart, relocation and restore')
incomplete=[]
try:
    run()
    assert not incomplete,incomplete
except Exception:
    if 'app' in globals() and app.poll() is None:shot('ae-stop')
    raise
