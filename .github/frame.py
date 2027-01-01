"""0.2.17/0.2.18 acceptance. No compilation or installation. All files belong to the run."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess as sp
import sys
import time
import zipfile

sys.path.insert(0,str(Path(__file__).resolve().parent))
from native018 import desktop, clock, mac

HERE=Path(__file__).resolve().parent
OLD='017'
NEW='018'
START=clock()
END=min(START+19*60,float(os.environ.get('PERF_CLOCK_END','inf')))
GUI_END=None

def check_room(root):
    if clock()>END-8:
        raise TimeoutError('Reached the script deadline')
    if shutil.disk_usage(root).free<9*1024**3:
        raise RuntimeError('Less than 9 GiB available')
def output(path,data):
    with path.open('x',encoding='utf8') as f:
        json.dump(data,f,ensure_ascii=False,indent=2,allow_nan=False)
        f.write('\n')

def sha(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for b in iter(lambda:f.read(1024*1024),b''):
            h.update(b)
    return h.hexdigest()

def environment(home):
    home.mkdir(exist_ok=True,parents=True)
    (home/'tmp').mkdir(exist_ok=True)
    env={k:v for k,v in os.environ.items() if not k.startswith('BAE_') and k not in ('RUST_LOG','RUST_BACKTRACE')}
    env.update(HOME=str(home),CFFIXED_USER_HOME=str(home),BAE_HOME=str(home/'BAE'),BAE_AEX_ONLY_PLUGIN_PATH='1',
               BAE_AEX_PLUGIN_PATH='',TMPDIR=str(home/'tmp')+os.sep,TEMP=str(home/'tmp'),TMP=str(home/'tmp'))
    return env

def call(exe,args,env,path,limit=35,stdin=None):
    check_room(path.parent)
    if path.exists():
        raise FileExistsError(path)
    started=clock()
    with (path.parent/(path.name+'.err')).open('xb') as err:
        r=sp.run([exe,*args],input=stdin,env=env,cwd=path.parent,timeout=min(limit,END-started-4),
                 stdout=sp.PIPE,stderr=err)
        elapsed=1000*(clock()-started)
    r.stderr=(path.parent/(path.name+'.err')).read_bytes()
    path.write_bytes(r.stdout+b'\n'+r.stderr)
    if re.search(rb'device (was )?lost|DXGI_ERROR_DEVICE|GPU hang|device removed',r.stderr+r.stdout,re.I):
        if os.name=='nt':
            (Path(os.environ['PERF_OUT'])/'gpu.stop').touch()
        raise SystemExit('GPU failure, stop')
    if r.returncode:
        raise RuntimeError('Non-zero exit '+str(r.returncode)+' in '+path.name)
    return elapsed,r.stdout.decode('utf-8','replace')

def script(exe,project,source,env,path,create=False):
    reqs=[]
    def add(method,params,idx=None):
        msg={'jsonrpc':'2.0','method':method,'params':params}
        if idx is not None:
            msg['id']=idx
        reqs.append(json.dumps(msg))
    add('initialize',{'protocolVersion':'2025-06-18','capabilities':{},
                      'clientInfo':{'name':'bae-release-check','version':'1'}},1)
    add('notifications/initialized',{})
    add('tools/call',{'name':'sublayer_set_edit_target','arguments':{'id':'root'}},2)
    add('tools/call',{'name':'script_run','arguments':{'source':source,'time_limit':30}},3)
    args=['mcp',str(project)]+(['--create'] if create else [])+['--permission','any-layer']
    _,text=call(exe,args,env,path,45,('\n'.join(reqs)+'\n').encode())
    answers=[json.loads(line) for line in text.splitlines() if line.startswith('{')]
    result=next((x.get('result',{}) for x in answers if x.get('id')==3),{}).get('structuredContent',{})
    if not result.get('ok'):
        raise RuntimeError('Script failed in '+path.name)
    return result

SCENE="""
(function(){
 var c=app.project.items.addComp("Plain",960,540,1,6,30);
 c.layers.addSolid([0.09,0.12,0.18],"Background",960,540,1,6);
 for(var i=0;i<10;i++){
    var s=c.layers.addSolid([.19+i*.07,.45,.83-i*.05],"Box "+i,80,54,1,6);
    var p=s.property("ADBE Transform Group").property("ADBE Position");
    p.setValueAtTime(0,[63+i*75,48+i*46]);
    p.setValueAtTime(6,[891-i*67,475-i*43]);
 }
 c.layers.addSolid([.92,.47,.12],"Control",156,122,1,6);
 return c.name;
})();
"""

base=Path(os.environ['RUNNER_TEMP'])/'pair'
stats=Path('readings').resolve()
stats.mkdir(exist_ok=True)
exes={'old':base/'BAE.app/Contents/MacOS/bae','new':Path('target/release/bae').resolve()}
def take(case,v,i):
    folder=base/(case+'-'+v+'-'+str(i))
    folder.mkdir()
    env=environment(base/('home-'+case+'-'+v))
    play=case=='play'
    try:
        row=desktop(exes[v],env,folder,clock()+36,base/'Plain.bae' if play else None,play)
    except Exception:
        logs=[folder/'native.log',folder/'native.out',*(Path(env['BAE_HOME'])/'logs').glob('*.log')]
        for p in logs:
            for line in p.read_text(errors='replace').splitlines():
                if 'window surface:' in line or 'play report:' in line or 'bae_frame:' in line:
                    print(line[:200])
        raise
    print(case,v,i,json.dumps(row),flush=True)
    time.sleep(.2)
    return row

def do(case,n):
    if case=='play':
        script(exes['old'],base/'Plain.bae',SCENE,environment(base/'setup'),base/'setup.log',True)
    cases={v:[] for v in exes}
    for i in range(-1 if case=='start' else 1,n+1):
        for v in ('old','new') if case=='start' or i%2 else ('new','old'):
            sample=take(case,v,i)
            if i>=1:
                output(stats/(case+'-'+v+'-'+str(i)+'.json'),sample)
                cases[v].append(sample)
    for key in (('first_ms',) if case=='start' else ('fps','play_first_ms','gap_ms','steady_gap_ms')):
        samples=[[v[key] for v in rows] for rows in cases.values()]
        a,b=map(statistics.median,samples)
        print('SUMMARY',case,key,a,b,round((b/a-1)*100,3) if a else None,flush=True)
if sys.argv[1]=='start':
    do('start',10)
else:
    do('play',3)
