"""Two local release trees, with production verification and 0.2.16 / 0.2.17 packages."""
from seal_package import earlier, unpack, OLD, MAC
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from contextlib import contextmanager, ExitStack
from tempfile import TemporaryDirectory
import hashlib, json, os, re, shutil, socket, subprocess as sp, sys, threading, time, traceback

FULL="BAE-0.2.17-"+OLD[0]
DELTA="BAE-0.2.17-from-0.2.16-"+OLD[0].replace(".dmg",".zip")
GITHUB="/FELIXDAD/BetterEffects/releases"
SITE="/bae/releases"
CUT=131072
PACKAGE=Path("signed").resolve()
def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def inventory(path):
    return {p.relative_to(path):digest(p) for p in path.rglob("*") if p.is_file()}

def root(exe):
    return exe.parents[2] if MAC else exe.parent

@contextmanager
def feed(prefix,case,wanted,requests):
    main=prefix==GITHUB
    if case=="offline" or (main and case=="refused"):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            yield str(sock.getsockname()[1])
        return
    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path==prefix+"/latest":
                name="latest"
            elif self.path.startswith(prefix+"/download/v0.2.17/"):
                name=self.path.removeprefix(prefix+"/download/v0.2.17/")
            else:
                self.send_error(404)
                return
            offset=self.headers.get("Range","")
            note=dict(feed="github" if main else "site",name=name,range=offset,at_ms=time.monotonic_ns()//1000000)
            requests.append(note)
            if main and case=="slow" and name=="latest":
                note["delay"]=25
                time.sleep(25)
                return
            if name=="latest":
                if main and case!="cut-check":
                    self.send_response(302)
                    self.send_header("Location",prefix+"/tag/v0.2.17")
                    self.end_headers()
                    return
                data=b"0.2.17\n"
            elif name in (wanted,wanted+".sig"):
                data=(PACKAGE/name).read_bytes()
                if case=="bad-signature" and name.endswith(".sig"):
                    data=b"not signed"
            else:
                self.send_error(404)
                return
            begin=0
            if offset:
                begin=int(re.fullmatch(r"bytes=(\d+)-",offset)[1])
                self.send_response(206)
                self.send_header("Content-Range",f"bytes {begin}-{len(data)-1}/{len(data)}")
            else:
                self.send_response(200)
            self.send_header("Accept-Ranges","bytes")
            self.send_header("Content-Length",str(len(data)-begin))
            self.end_headers()
            end=len(data)
            if main:
                if case=="cut-check" and name=="latest": end=2
                if case=="cut-sig" and name==wanted+".sig": end=64
                if case=="cut-body" and name==wanted: end=CUT
            note.update(start=begin,bytes=end-begin)
            if main and name==wanted and case in ("slow-body","stalled"):
                note["bytes"]=0
                until=time.monotonic()+14
                while time.monotonic()<until:
                    if case=="stalled" and note["bytes"]>=CUT:
                        time.sleep(.15)
                        continue
                    lo=begin+note["bytes"]
                    chunk=CUT if case=="stalled" else 16384
                    try:
                        self.wfile.write(data[lo:lo+chunk])
                        self.wfile.flush()
                    except OSError:
                        break
                    note["bytes"]+=chunk
                    time.sleep(.25)
                self.close_connection=True
                return
            self.wfile.write(data[begin:end])
            self.wfile.flush()
            self.close_connection=True
    with ThreadingHTTPServer(("127.0.0.1",0),Page) as httpd:
        threading.Thread(target=httpd.serve_forever,daemon=True).start()
        try:
            yield str(httpd.server_port)
        finally:
            httpd.shutdown()

def run(helper,previous,expected,result):
    case,mode=result["case"],result["mode"]
    wanted=DELTA if mode=="delta" else FULL
    events=result["events"]
    with TemporaryDirectory(dir=Path.cwd(),prefix="m-") as work, ExitStack() as stack:
        folder=Path(work).resolve()
        os.environ["BAE_HOME"]=str(folder/"user")
        original=root(previous)
        copy=folder/("BAE.app" if MAC else "old")
        if MAC:
            sp.run(["ditto",original,copy],check=True)
        else:
            shutil.copytree(original,copy)
        exe=copy/previous.relative_to(original)
        waiting=folder/".BAE-update" if MAC else copy/".update"
        gh,site=(stack.enter_context(feed(label,case,wanted,events)) for label in (GITHUB,SITE))
        p=sp.run([helper,exe,gh,site,case],cwd=folder,stdin=sp.DEVNULL,
                 stdout=sp.PIPE,stderr=sp.STDOUT,timeout=240)
        log=p.stdout.decode(errors="replace")
        print(log.strip())
        assert not p.returncode,p.returncode
        result.update(ms=int(re.search(r"CHECK_MS (\d+)",log)[1]))
        left=[row["name"] for row in events if row["feed"]=="github"]
        right=[row["name"] for row in events if row["feed"]=="site"]
        sig=wanted+".sig"
        if case=="offline":
            assert not events and "OFFLINE BAE cannot reach the download servers." in log
            assert not (waiting/"state.json").exists()
            return
        if case=="bad-signature":
            assert sig in left and sig in right and "UNTRUSTED rejected" in log
            assert wanted not in left+right and not (waiting/"state.json").exists()
            return
        if case=="normal":
            assert left==["latest",sig,wanted] and not right
            assert result["ms"]<4000, result["ms"]
        else:
            assert wanted in right
            if case in ("refused","slow","cut-check"):
                assert "latest" in right and sig in right
                assert left==([] if case=="refused" else ["latest"]),left
                if case=="slow": assert 6000<=result["ms"]<11500
            if case=="cut-sig":
                assert sig in left and sig in right and wanted not in left
            if case in ("slow-body","stalled"):
                first,second=[row for row in events if row["name"]==wanted]
                assert (first["feed"],second["feed"])==("github","site")
                result["switch_ms"]=second["at_ms"]-first["at_ms"]
                prefix=second["start"]
                result["resume_bytes"]=prefix
                assert 4000<=result["switch_ms"]<9000
                assert second["range"]==f"bytes={prefix}-" and 0<prefix<=(PACKAGE/wanted).stat().st_size
                assert prefix+second["bytes"]==(PACKAGE/wanted).stat().st_size
                if case=="stalled":assert prefix==CUT
                assert "SWITCHED" in log
            if case=="cut-body":
                first,second=[row for row in events if row["name"]==wanted]
                assert first["feed"]=="github" and first["bytes"]==CUT
                assert second["feed"]=="site" and second["range"]==f"bytes={CUT}-"
                assert first["bytes"]+second["bytes"]==(PACKAGE/wanted).stat().st_size
        assert "VERIFIED 0.2.17" in log
        state=json.loads((waiting/"state.json").read_bytes())
        assert (state["from"],state["to"],state["phase"])==("0.2.16","0.2.17","ready")
        staged=waiting/"new"/"BAE.app" if MAC else waiting/"new"
        actual=inventory(staged)
        assert actual==expected,([str(f) for f in expected if actual.get(f)!=expected[f]][:6],
                                 [str(f) for f in set(actual)-set(expected)][:6])
        result.update(staged=len(actual),digest=digest(PACKAGE/wanted))

def main():
    assert os.getenv("GITHUB_ACTIONS")=="true" and sys.platform in ("win32","darwin")
    for line in Path(__file__).with_name("mirror.sha256").read_text().splitlines():
        h,name=line.split()
        if name.endswith(".sig") or "-from-" in name or name==FULL:
            assert digest(PACKAGE/name)==h,name
    os.environ["NO_PROXY"]=os.environ["no_proxy"]="127.0.0.1,localhost"
    helper=Path(sys.argv[1]).resolve(strict=True)
    with TemporaryDirectory() as tmp:
        previous=earlier(Path(tmp))
        latest=unpack(PACKAGE/FULL,Path(tmp)/"latest")
        assert os.environ["BAE_BUILD_SHA"].encode() in latest.read_bytes()
        expected=inventory(root(latest))
        assert len(expected)>50
        results=[]
        cases=[("normal","delta")]
        cases.extend((case,mode) for case in ("refused","slow","cut-check","cut-sig","cut-body","slow-body","stalled")
                     for mode in ("full","delta"))
        cases.extend([("offline","none"),("bad-signature","full")])
        for case,mode in cases:
            result=dict(case=case,mode=mode,events=[])
            results.append(result)
            print("BEGIN",case,mode)
            try:
                run(helper,previous,expected,result)
                result["ok"]=True
            except Exception as error:
                traceback.print_exc()
                result.update(ok=False,error=repr(error))
            print("RESULT",result)
            Path("mirror.json").write_text(json.dumps(results,indent=2)+"\n")
        assert all(r["ok"] for r in results)
if __name__=="__main__":
    main()
