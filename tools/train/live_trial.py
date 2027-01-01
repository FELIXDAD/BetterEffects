"""Only the update processes see an offline GitHub. All certificates and keys are unchanged."""
from pathlib import Path
import tempfile,json,os,sys,subprocess as sp,threading,http.server,time,hashlib
from seal_package import earlier,unpack,MAC,OLD
assert os.environ.get("GITHUB_ACTIONS")=="true"
helper=Path(sys.argv[1]).resolve(strict=True)
log=Path("proof/result.json")
blocked=[]
class Refuse(http.server.BaseHTTPRequestHandler):
    def do_CONNECT(self):
        blocked.append(self.path)
        self.send_error(503)
def root(exe):return exe.parents[2] if MAC else exe.parent
def inventory(folder):
    return {f.relative_to(folder):hashlib.sha256(f.read_bytes()).hexdigest() for f in folder.rglob("*")
            if ".update" not in f.relative_to(folder).parts and f.is_file()}
with tempfile.TemporaryDirectory() as temp, http.server.ThreadingHTTPServer(("127.0.0.1",0), Refuse) as deny:
    base=Path(temp).resolve()
    old=earlier(base)
    assert b"005f09183741dae5101b424ae3b878a91c495d67" in old.read_bytes()
    archive=Path('BAE-0.2.17-'+OLD[0]).resolve(strict=True)
    latest=unpack(archive,base/"official")
    expected=inventory(root(latest))
    assert os.environ["BAE_BUILD_SHA"].encode() in latest.read_bytes()
    threading.Thread(target=deny.serve_forever,daemon=True).start()
    env=dict(os.environ,BAE_LANG="en",HOME=str(base/"private-profile"),BAE_HOME=str(base/"user"))
    for name in ["HTTPS_PROXY","HTTP_PROXY","ALL_PROXY","NO_PROXY"]:
        env[name]=env[name.lower()]="rimlight.studio,127.0.0.1,localhost" if name=="NO_PROXY" else f"http://127.0.0.1:{deny.server_port}"
    def command(*cmd):
        p=sp.run(cmd,cwd=base,stdin=sp.DEVNULL,env=env,stdout=sp.PIPE,stderr=sp.STDOUT,timeout=195)
        text=p.stdout.decode("utf8","replace")
        print(text)
        return p.returncode,text
    code,reason=command(old,"update","--check")
    assert code!=0 and blocked
    a=len(blocked)
    code,msg=command(latest,"update","--check")
    assert code==0 and "0.2.17" in msg and len(blocked)>a
    b=len(blocked)
    code,installed=command(helper,old)
    assert code==0 and "SIGNED UPDATE 0.2.17 rimlight.studio" in installed and len(blocked)>b
    assert all(s=="github.com:443" for s in blocked),blocked
    state=(root(old).parent/".BAE-update" if MAC else root(old)/".update")/"state.json"
    limit=time.monotonic()+120
    while time.monotonic()<limit:
        if state.is_file():
            data=json.loads(state.read_bytes())
            assert data["phase"] not in ("back","returning"),data.get("why")
            if data["phase"]=="good":break
        time.sleep(.25)
    else:raise TimeoutError("update state")
    assert (data["from"],data["to"])==("0.2.16","0.2.17")
    time.sleep(3)
    assert inventory(root(old))==expected
    code,v=command(old,"--version")
    assert code==0 and "0.2.17" in v
    if MAC:sp.run(["codesign","--verify","--deep","--strict",root(old)],check=True)
    report=dict(old_offline=reason,new_check=msg,verified=installed,version=v,files=len(expected),phase=data["phase"],refused=blocked)
    log.write_text(json.dumps(report,indent=2))
    print(report)
