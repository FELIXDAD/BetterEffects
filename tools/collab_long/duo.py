"""Loopback only. Two independent clients open one project over separate SMB connections."""
import os, json, pathlib, secrets, socket, subprocess, time, sys, tempfile, threading, shutil
P = pathlib.Path
base = P(os.environ['RUNNER_TEMP']) / 'duo'
base.mkdir()
seed = (P('seeds') / 'seed-1331.bae').resolve()
meta = json.loads(P(str(seed)+'.json').read_text())
bin_dir = P('target/release').resolve()
procs = []
start = time.monotonic()
def show(label, *args):
    print(round(time.monotonic()-start, 3), label, *args, flush=True)
def memory(label):
    for proc in list(procs):
        if proc.poll() is not None:
            continue
        data = P('/proc',str(proc.pid),'status').read_text().splitlines()
        show(label, proc.name, ' '.join(x for x in data if x.startswith(('VmRSS:', 'VmHWM:'))))
def guard():
    while True:
        free = int(next(x for x in P('/proc/meminfo').read_text().splitlines() if x.startswith('MemAvailable:')).split()[1])
        if free < 768*1024:
            show('LOW_HOST_MEMORY_KIB',free)
            memory('before-stop')
            for proc in list(procs):
                proc.kill()
            return
        time.sleep(0.25)
def launch(name, argv, **kw):
    d = base/name
    d.mkdir()
    env = dict(os.environ, HOME=str(d), BAE_HOME=str(d), **kw)
    proc = subprocess.Popen(argv,cwd=d,env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE if name!='hub' else subprocess.DEVNULL,stderr=(d/'steps').open('w'),text=True)
    proc.name=name
    procs.append(proc)
    return proc
def ask(p,op,**kw):
    print(json.dumps(dict(op=op,**kw)),file=p.stdin,flush=True)
    answer = p.stdout.readline()
    assert answer,(p.name, op, p.poll())
    reply=json.loads(answer)
    assert reply['ok']
    if op not in ('init','status'):
        show(p.name,op,reply['us'],reply['value'])
    return reply['value']
def wait(nodes,versions,require_confirmation=False):
    next_report=time.monotonic()
    end=time.monotonic()+360
    while time.monotonic()<end:
        sa,sb=[ask(p,'status') for p in (a,b)]
        if time.monotonic() >= next_report:
            show('progress',sa,sb)
            for p in (a,b): ask(p,'probe')
            next_report=time.monotonic()+45
        if all(s['online'] and (not require_confirmation or s['confirmed']) and s['nodes']==nodes and s['versions']==versions for s in (sa,sb)) and sa['head']==sb['head']:
            show('settled',nodes,versions,[(s['peak_us'],s['errors'],s['confirmed']) for s in (sa,sb)])
            for p in (a,b): ask(p,'probe')
            memory('settled')
            return
        time.sleep(.25)
    show('timeout',sa,sb)
    raise RuntimeError('did not settle')
def same(x,y):
    left=x.read_bytes().splitlines()
    right=y.read_bytes().splitlines()
    assert len(left)==len(right) and len(left)>=meta['nodes']
    for i,(l,r) in enumerate(zip(left,right)):
        assert l==r, (x.name,y.name,i)
    show('MATCH',x.name,y.name,len(left))
try:
    threading.Thread(target=guard,daemon=True).start()
    mounts=P(os.environ["SMB_MOUNTS"])
    shutil.copyfile(seed, P(os.environ["SMB_ROOT"])/'film.bae')
    a,b=[launch(lang,[bin_dir/'bae','--remote-test'],BAE_LANG=lang) for lang in ('zh','en')]
    for i,p in enumerate((a,b)):
        ask(p,'init',actor=i)
    ask(a,'open',file=str(mounts/'0'/'film.bae'))
    ask(a,'checkpoint',name='first')
    memory('opened')
    ask(a,'folder')
    join=time.monotonic()
    ask(b,'open',file=str(mounts/'1'/'film.bae'))
    ask(b,'folder')
    wait(meta['nodes'],1)
    show('SMB_JOIN_SECONDS',time.monotonic()-join)
    for p in (a,b):
        target=base/(p.name+'-original')
        ask(p,'dump',file=str(target))
        view=base/(p.name+'-first')
        result=ask(p,'view',file=str(view),name='first')
        assert result['error'] is None and result['replay']==0
        same(target,view)
        memory('first')
    same(base/'zh-original',base/'en-original')
    ask(a,'advance')
    ask(a,'checkpoint',name='current')
    wait(meta['nodes']+1,2)
    for p in (a,b):
        view=base/(p.name+'-current')
        result=ask(p,'view',file=str(view),name='current')
        assert result['error'] is None and result['replay']==0
    same(base/'zh-current',base/'en-current')
    memory('current')
    for p in (a,b):
        view=base/(p.name+'-old')
        result=ask(p,'view',file=str(view),name='first')
        assert result['replay']>0
        if result['error'] is None:
            same(base/'zh-original',view)
        else:
            assert ('打开旧版本' if p is a else 'open an older version') in result['error']
            assert 'GB' in result['error'] and not view.exists()
        memory('past')
        after=base/(p.name+'-after')
        ask(p,'dump',file=str(after))
        same(after,base/'zh-current')
    wait(meta['nodes']+1,2)
    show('CONTENT_PASS')
    wait(meta['nodes']+1,2,True)
    show('BASE_PASS')
    for k in range(25):
        for p in (a,b):
            ask(p,'concurrent',k=k)
        time.sleep(.025)
    wait(meta['nodes']+51,2,True)
    for p in (a,b): ask(p,'dump',file=str(base/(p.name+'-end')))
    same(base/'zh-end',base/'en-end')
    for k in range(8):
        sent=time.monotonic()
        value='drag'+str(k)
        ask(a,'mark',value=value)
        while ask(b,'status')['ping'][0]!=value:
            assert time.monotonic()-sent<30
            time.sleep(.005)
        show('VISIBLE_MS',k,(time.monotonic()-sent)*1000)
    wait(meta['nodes']+51,2,True)
    for p in (a,b): ask(p,'dump',file=str(base/(p.name+'-drag')))
    same(base/'zh-drag',base/'en-drag')
    show('PASS')
finally:
    for f in P(os.environ['SMB_ROOT']).rglob('*'):
        if f.is_file(): show('share',f.name,f.stat().st_size)
    for p in reversed(procs):
        if p.poll() is None: p.terminate()

    for proc in procs:
        proc.wait(timeout=10)
        for line in (base/proc.name/'steps').read_text().splitlines():
            if line.startswith("TRACE "):
                show(proc.name,line)
