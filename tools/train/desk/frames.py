from seal_package import *
from shipped_shaders import Bae
import shutil,time,subprocess as sp
from PIL import Image,ImageChops
work=base/"three"
work.mkdir()
proof=base/"evidence/three"
proof.mkdir()
sample=work/"original.bae"
names=["motion blur","mask moving","3D layers through each other"]
def call(ver,create=False):
    exe=package(ver)
    where=work/("seed" if create else f"v{ver}")
    where.mkdir()
    project=sample if create else where/"original.bae"
    if not create:shutil.copyfile(sample,project)
    b=Bae.__new__(Bae)
    b.count=0
    with (where/"stderr.log").open("xb") as log:
        b.process=sp.Popen([exe,"--safe-mode","mcp","--permission","any-layer",*(["--create"] if create else []),project],
            cwd=where,env=dict(os.environ,BAE_HOME=str(where/"home")),stdin=sp.PIPE,stdout=sp.PIPE,
            stderr=log,text=True,encoding="utf-8")
    b.call("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"three","version":"1"}})
    b.send({"method":"notifications/initialized"})
    return b,where
b,_=call(16,True)
try:
    built=b.script((base/"three.jsx").read_text(encoding="utf-8"))
    assert set(built.split("|"))==set(names),str(built)[:300]
finally:b.close()
assert b.process.returncode==0 and sample.stat().st_size>0
result={"source":hashlib.sha256(sample.read_bytes()).hexdigest(),"frames":24,"timing":"seconds including PNG and file writes","cases":[]}
times={}
for version in (17,):
    b,where=call(version)
    try:
        for i,name in enumerate(names):
            pre='var c=null; for(var k=1;k<=app.project.numItems;k++){if(app.project.item(k).name==='+json.dumps(name)+'){c=app.project.item(k);break;}}'
            assert b.script(pre+'c.name;')==name
            prefix=json.dumps((where/str(i)).as_posix())
            warm=pre+'c.saveFrameToPng(0,new File('+prefix+'+"-warm.png"));"ok";'
            assert b.script(warm)=="ok"
            source=pre+'for(var n=1;n<=2;n++){c.saveFrameToPng(n/25,new File('+prefix+'+"-"+n+".png"));}"ok";'
            t=time.perf_counter()
            assert b.script(source)=="ok"
            times[version,i]=round(time.perf_counter()-t,5)
            print("RENDER",version,name,times[version,i],flush=True)
    finally:b.close()
    assert b.process.returncode==0
