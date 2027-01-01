from seal_package import *
from windows_util import *
from shipped_shaders import Bae
work=base/'sync'
work.mkdir()
proof=base/'evidence/sync.json'
shared=work/'Shared'
backing=work/'Backing'
backing.mkdir()
project=shared/'Studio.bae'
results=[]
def record(case,**e):
    print(case,e,flush=True)
    results.append(dict(case=case,**e))
    proof.write_text(json.dumps(results,indent=2))
def junction():
    assert not shared.exists() and backing.resolve()==backing
    sp.run(['cmd.exe','/d','/c','mklink','/J',shared,backing],check=True)
    assert linked()
def linked():
    return shared.exists() and bool(shared.lstat().st_file_attributes & 1024) and shared.samefile(backing)
def detach():
    assert linked()
    os.rmdir(shared)
    assert backing.exists() and not shared.exists()
def add(a,name):
    assert a.js('app.project.items.addComp("'+name+'",320,180,1,1,25);"ok";')=="ok"
def names(a):
    s=a.js('var n=[];for(var i=1;i<=app.project.numItems;i++)n.push(app.project.item(i).name);n.join(",");')
    return sorted(s.split(','))
def watch(a):
    if 'Keep All' in a.labels():
        accessible(a.p,a.h,'Keep All')
        wait(lambda:'Keep All' not in a.labels(),16,'invitation')
        time.sleep(1)
    if any('settings changed' in s for s in a.labels()):
        accessible(a.p,a.h,'OK')
def seed():
    b=Bae.__new__(Bae)
    b.count=0
    with (work/'creation.log').open('xb') as f:
        b.process=sp.Popen([package(16),"--safe-mode","mcp","--permission","any-layer","--create",backing/"Studio.bae"],
               cwd=work,env=dict(os.environ,BAE_HOME=str(work/"seed")),stdin=sp.PIPE,stdout=sp.PIPE,stderr=f,text=True,encoding="utf-8")
    try:
        b.call("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"release","version":"1"}})
        b.send({"method":"notifications/initialized"})
        assert b.script('app.project.items.addComp("Original",320,180,1,1,25);"ok";')=="ok"
    finally:b.close()
    assert b.process.returncode==0
seed()
exe=package(17)
junction()
try:
    assert project.stat().st_size>0
    a=Desktop(exe,work/"a",project)
    assert names(a)==["Original"]
    b=Desktop(exe,work/"b",project)
    assert a.p.pid!=b.p.pid and names(b)==["Original"]
    wait(lambda:'Keep All' in a.labels() or 'Keep All' in b.labels(),50,'two-window invitation')
    for w in [b,a]:watch(w)
    ids=[next(w.home.rglob('collab-client-id')).read_text().strip() for w in (a,b)]
    assert all(ids) and ids[0]!=ids[1]
    record('open',pids=[a.p.pid,b.p.pid],distinct=True)
    for w in [b,a]:w.close()
finally:
    if linked():detach()
