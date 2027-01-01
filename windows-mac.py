"""Use only this disposable runner's BAE process and its own UI elements."""
from pathlib import Path
import atexit,json,os,re,subprocess as sp,sys,time,traceback
assert os.environ.get('GITHUB_ACTIONS')=='true' and sys.platform=='darwin'
work=Path('rehearsal').resolve()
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
server=sp.Popen([sys.executable,'flow.py','serve',work],stdout=open(out/'serve.log','w'),stderr=sp.STDOUT)
atexit.register(stop,server)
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
def stage(value):
    installed()
    if not find('Check Now'):click('Installed')
    switch(value)
    see('Check Now',20)
    click('Check Now')
def install(name,ident):
    click('Install '+name)
    see('Allow and Install',25)
    assert not (home/'plugins'/ident/'1.0.0').exists()
    shot('permission-'+ident)
    click('Allow and Install')
    assert until(lambda:(home/'plugins'/ident/'1.0.0'/'bae-plugin.toml').exists())
    time.sleep(1)
    shot('installed-'+ident)
    print('Installed with permission',ident,flush=True)
def opened():
    return find('.*(Align X|Horizontal|Align Positions|Align the first|Align selected).*')
def save_quit():
    mt('terminate',app.pid)
    app.wait(30)
def run_js(source):
    import urllib.request,urllib.parse
    def endpoint():
        for f in home.rglob('mcp-endpoint.json'):
            d=json.loads(f.read_text('utf-8'))
            if d.get('pid')==app.pid:return d
    ep=until(endpoint,10)
    if not ep:raise RuntimeError('No app endpoint')
    assert urllib.parse.urlparse(ep['url']).hostname in ('127.0.0.1','localhost','::1')
    headers={'Authorization':'Bearer '+ep['token'],'Accept':'application/json, text/event-stream','Content-Type':'application/json'}
    def send(method,params,n=None):
        data={'jsonrpc':'2.0','method':method,'params':params}
        if n is not None:data.update(id=n)
        with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(urllib.request.Request(ep['url'],json.dumps(data).encode(),headers),timeout=15) as result:
            if result.headers.get('Mcp-Session-Id'):
                headers['Mcp-Session-Id']=result.headers['Mcp-Session-Id']
            if n is not None:return json.loads(result.read())
    send('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'check','version':'1'}},1)
    send('notifications/initialized',{})
    response=send('tools/call',{'name':'script_run','arguments':{'source':source}},2)
    result=response.get('result',{})
    assert not result.get('isError'), 'fixture script failed'
    text=''.join(c.get('text','') for c in result.get('content',[]))
    try:return str(json.loads(text)['output']['result'])
    except Exception:return text
def draw():
    from PIL import Image
    script="""var c = app.project.items.addComp("Curve",960,540,1,4,25);
    var l=c.layers.addSolid([0.11,0.46,0.78],"Ribbon",680,250,1,4);
    l.label=1;c.openInViewer();l.selected=true;"made";"""
    assert 'made' in run_js(script)
    time.sleep(2)
    click('Pen Tool',right=True)
    shot('flyout')
    click('B.Spline Pen')
    shot('custom-pen')
    screen=Image.open(out/'custom-pen.png').convert('RGB')
    width=int(sp.check_output(['osascript','-l','JavaScript','-e','ObjC.import("AppKit"); $.NSScreen.mainScreen.frame.size.width'],text=True))
    scale=screen.width/width
    rows=[]
    for y in range(int(105*scale),screen.height//4*3,4):
        xs=[]
        for x in range(screen.width//8,screen.width*7//8,4):
            r,g,b=screen.getpixel((x,y))
            if b>135 and b>g+25 and g>r+22:xs.append(x)
        if len(xs)>20: rows.append((xs[0],y,xs[-1]))
    assert len(rows)>8, 'no test solid'
    from statistics import median
    x0,y0,x1,y1=median(a for a,_,_ in rows),rows[0][1],median(b for _,_,b in rows),rows[-1][1]
    for u,v in ((.1,.7),(.28,.18),(.55,.75),(.86,.2)):
        mt('click',(x0+(x1-x0)*u)/scale,(y0+(y1-y0)*v)/scale)
        time.sleep(.65)
    shot('pen-path')
    n=run_js('app.project.activeItem.layer(1).property("ADBE Mask Parade").property(1).property("ADBE Mask Shape").value.vertices.length;')
    print('B-Spline Pen vertices',n[:100],flush=True)
    assert int(n)==6
    mt('key',53)
def discard_fixture():
    script='app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);"closed";'
    assert 'closed' in run_js(script)
    time.sleep(.7)

def flow():
    start(1)
    market()
    if find('All Plug-ins'): click('All Plug-ins')
    shot('first-catalog')
    install('Align positions','com.example.panel-align')
    install('B-Spline Pen','org.bae.bspline')
    close_market()
    menu('Window','Extensions','Align positions')
    panel_ready=until(opened,8)
    print('Panel accessible',panel_ready,flush=True)
    time.sleep(2)
    shot('panel')
    problems=[] if panel_ready else ['panel accessibility']
    try:draw()
    except Exception:
        shot('pen-failed')
        traceback.print_exc()
        problems.append('pen')
    finally:
        try:discard_fixture()
        except Exception:traceback.print_exc()
    stage('offline')
    time.sleep(2)
    shot('offline')
    stage('damaged')
    click('Update Align positions')
    time.sleep(2)
    shot('damaged')
    assert (home/'plugins/com.example.panel-align/1.0.0/bae-plugin.toml').exists()
    assert not (home/'plugins/com.example.panel-align/1.1.0/bae-plugin.toml').exists()
    if find('OK'): click('OK')
    stage('2')
    click('Update Align positions')
    assert until(lambda:(home/'plugins/com.example.panel-align/1.1.0/bae-plugin.toml').exists())
    shot('updated')
    click('Go Back to 1.0.0 Align positions')
    see('Update Align positions')
    shot('rolled-back')
    click('Update Align positions')
    see('Go Back to 1.0.0 Align positions')
    shot('reapplied')
    scan()
    shot('scanned')
    click('Uninstall Market Compass(?:\\.jsx)?')
    click('Remove from BAE')
    if not find('Restore Market Compass.*'):click('Removed')
    see('Restore Market Compass.*')
    shot('removed')
    assert (work/'ae/Scripts/Market Compass.jsx').read_text()=='var compass = "Rehearsal";\n'
    click('Restore Market Compass.*')
    see('Uninstall Market Compass.*')
    shot('restored')
    close_market()
    save_quit()
    start(2)
    if not until(opened,12):problems.append('panel reopen accessibility')
    time.sleep(2)
    shot('returned')
    scan()
    see('Uninstall Market Compass.*')
    shot('still-installed')
    click('Installed')
    stage('3')
    click('Update Align positions')
    see('Allow and Install',25)
    shot('additional-permission')
    click('Cancel')
    assert not (home/'plugins/com.example.panel-align/1.2.0').exists()
    stage('4')
    time.sleep(3)
    shot('withdrawn')
    close_market()
    save_quit()
    start(3)
    time.sleep(3)
    shot('blocked')
    assert not find('Align X|Align Y')
    print('Withdrawal checked',flush=True)
    save_quit()
    assert not problems, problems
    print('PASSED: install, open, select pen, update, remove, restore, reopen, refuse additional permission, withdraw')
try:flow()
except Exception:
    if app.poll() is None:shot('stopped')
    raise
