"""Loopback only. The real hub and two independent CLI instances use one seed."""
import os, json, pathlib, secrets, socket, subprocess, time, sys, tempfile, threading, shutil
P = pathlib.Path
base = P(os.environ['RUNNER_TEMP']) / 'duo'
base.mkdir()
seed = (P('seeds') / 'seed-335.bae').resolve()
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
def wait(nodes,versions):
    end=time.monotonic()+360
    while time.monotonic()<end:
        sa,sb=[ask(p,'status') for p in (a,b)]
        if all(s['confirmed'] and s['nodes']==nodes and s['versions']==versions for s in (sa,sb)) and sa['head']==sb['head']:
            show('settled',nodes,versions,[(s['peak_us'],s['errors']) for s in (sa,sb)])
            memory('settled')
            return
        time.sleep(.25)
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
    key=secrets.token_hex(32)
    addr='127.0.0.1:18372'
    hub=launch('hub',[bin_dir/'bae-hub','--listen',addr],BAE_HUB_TOKEN=key)
    for _ in range(100):
        try:
            socket.create_connection(('127.0.0.1',18372),timeout=1).close()
            break
        except OSError:
            time.sleep(.1)
    assert hub.poll() is None
    a,b=[launch(lang,[bin_dir/'bae','--remote-test'],BAE_LANG=lang) for lang in ('zh','en')]
    for i,p in enumerate((a,b)):
        ask(p,'init',actor=i)
    ask(a,'open',file=str(seed))
    ask(a,'checkpoint',name='first')
    memory('opened')
    link=dict(room='film',address=addr,token=key)
    ask(a,'share',**link)
    ask(b,'join',**link)
    wait(meta['nodes'],1)
    for p in (a,b):
        target=base/(p.name+'-original')
        ask(p,'dump',file=str(target))
        view=base/(p.name+'-first')
        result=ask(p,'view',file=str(view),name='first')
        assert result['error'] is None and result['replay']==0
        same(target,view)
        memory('first')
    same(base/'zh-original',base/'en-original')
    for i in range(3):
        show('before_edit',i)
        ask(a,'advance',k=i)
        ask(a,'checkpoint',name='post'+str(i))
        wait(meta['nodes']+1+i,2+i)
        show('after_edit',i)
    show('PASS')
finally:
    for p in reversed(procs):
        if p.poll() is None: p.terminate()

    for proc in procs:
        proc.wait(timeout=10)
        for line in (base/proc.name/'steps').read_text().splitlines():
            if line.startswith("TRACE "):
                show(proc.name, line)
