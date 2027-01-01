"""Run in a disposable Windows Actions desktop with a freshly created profile."""
import ctypes as C
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time
import traceback
from ctypes import wintypes as W
from PIL import ImageGrab
from bae_window import Bae, U, until
from use_mouse import Mouse
from extension_pages import make, where
from panel_checks import unsigned

assert os.environ.get("GITHUB_ACTIONS") == "true"
exe = str(Path(sys.argv[1]).resolve())
base = sys.argv[2] == "baseline"
result = Path("screenshots",sys.argv[2]).resolve()
result.mkdir(exist_ok=True,parents=True)
tint = (28,113,139)
prefs = {"startup_repair.enable_home_screen":False, "appearance.language":"en",
         "previews.cache_frames_when_idle":False, "scripting_expressions.allow_scripts_to_write_files":False}
HTML = r"""<!doctype html><meta charset="utf-8"><style>
body { color:white; background:#1c718b; font:18px/1.6 "Segoe UI"; margin:22px; }
div {white-space:pre-wrap;word-break:break-word}
</style><h2>Panel API check</h2><div id="reply"></div>
<script>
var host=window.__adobe_cep__, data={}, out=document.getElementById("reply");
function show(k,v) {
  data[k]=v;
  out.innerText=Object.keys(data).map(key=>key+'   '+JSON.stringify(data[key])).join('\n');
  cep.fs.writeFile(DEST,JSON.stringify(data));
}
function query(k,fn) {
  try {fn()} catch(e){show(k,String(e))}
}
show("ready",true);
query("sync",()=>show("sync",host.invokeSync("getMousePosition","")));
query("async",()=>host.invokeAsync("getMousePosition","",v=>show("async",v)));
query("script",()=>host.evalScript("var pt=ScriptUI.environment.mousePosition; pt ? pt[0]+','+pt[1] : 'unavailable'",v=>show("script",v)));
query("accessors",()=>host.evalScript("var n=2,o={get key(){return n+1;},set key(x){n=x;}};o.key=11;String(o.key)",v=>show("accessors",v)));
query("keys",()=>host.evalScript("var a=app.preferences, s='General Section',k='Shortcut File Location';var name=a.havePref(s,k)?a.getPrefAsString(s,k):'none';var f=new File(Folder.userData.fsName+'/Adobe/After Effects/26.2/aeks/'+name); var answer=name; if(f.open('r')){answer+=' '+f.read();f.close();} answer;",v=>show("keys",v)));
</script>"""

def ask_acl(profile, deny):
    # A disposable profile, local to this job and created by this invocation.
    account="*S-1-1-0"
    if not deny:
        sp.run(["icacls",str(profile),"/remove:d",account],check=True)
        return
    kernel=C.WinDLL("kernel32",use_last_error=True)
    open_dir=kernel.CreateFileW
    open_dir.restype=W.HANDLE
    open_dir.argtypes=[W.LPCWSTR,W.DWORD,W.DWORD,C.c_void_p,W.DWORD,W.DWORD,W.HANDLE]
    kernel.CloseHandle.argtypes=[W.HANDLE]
    for rights in ["(OI)(CI)(W)", "(OI)(CI)(RX,W)", "(OI)(CI)(F)"]:
        sp.run(["icacls",str(profile),"/deny",account+":"+rights],check=True)
        sp.run(["icacls",str(profile)],check=True)
        handle=open_dir(str(profile),6,7,None,3,0x02000000,None)
        code=C.get_last_error()
        if handle==C.c_void_p(-1).value:
            print("ACL confirmed",code,C.FormatError(code),flush=True)
            assert code==5
            return
        kernel.CloseHandle(handle)
    raise AssertionError("Windows did not block the browser profile")

def popup(bae):
    window=bae.dialog()
    if not window: return []
    found=[]
    def read(w,*unused):
        b=C.create_unicode_buffer(1024)
        U.GetWindowTextW(w,b,len(b))
        if b.value: found.append(b.value)
        return True
    read(window)
    U.EnumChildWindows(window,C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(read),0)
    return found

def probe(block):
    key="denied" if block else "clean"
    import tempfile
    work=Path(tempfile.mkdtemp(prefix="panel-verify-",dir=os.environ["LOCALAPPDATA"]))
    home=work/"home"
    (home/"config").mkdir(parents=True)
    profile=home/"cache/cep"
    answer=work/"reply.json"
    ext=Path(make(str(home), {"probe":tint}," ",480))
    (ext/"probe.html").write_text(HTML.replace("DEST",json.dumps(str(answer))),encoding="utf-8")
    if block:
        (profile/"EBWebView").mkdir(parents=True)
        ask_acl(profile,True)
    bae=None
    try:
        bae=Bae(exe,str(work),prefs,"info",str(home))
        assert until(bae.endpoint,90,"endpoint")
        bae.prepared(120)
        bae.front()
        mouse=Mouse(bae,"")
        mouse.menu("Window","Extensions","Cover probe")
        until(lambda:answer.exists() or bae.dialog(),38,None)
        time.sleep(3)
        pop=popup(bae)
        im=ImageGrab.grab().convert('RGB')
        im.save(result/(key+".png"))
        pos=W.POINT()
        U.GetCursorPos(C.byref(pos))
        data=json.loads(answer.read_text(encoding="utf-8-sig")) if answer.exists() else {}
        log=Path(bae.log.name).read_text(encoding="utf-8",errors="replace")
        errors=[s[-330:] for s in log.splitlines() if any(t in s.lower() for t in ("access","denied","os error 5","0x80070005","webview2","cannot open the page"))]
        report={"case":key,"acl":block,"cursor":[pos.x,pos.y],"popup":pop,"reply":data,
                "fallback":(home/"cache/cep-webview").is_dir(),"log":errors[-5:]}
        print("RESULT",json.dumps(report,ensure_ascii=True),flush=True)
        (result/(key+".json")).write_text(json.dumps(report,indent=2))
        if base:
            assert not data,report
            return
        assert data["ready"] and not pop and where(im,tint)[1]>3000
        assert data["accessors"]=="12"
        assert data["script"]==f"{pos.x},{pos.y}"
        assert json.loads(data["sync"])==json.loads(data["async"])=={"x":pos.x,"y":pos.y}
        assert data["keys"]=="Probe-keys.txt CompSettings=(F5)"
        if block: assert report["fallback"]
    finally:
        if bae:
            bae.process.kill()
            bae.process.wait(15)
        if block: ask_acl(profile,False)

# This runner has no After Effects installation. Only create a brand new
# directory, never write into an existing preferences folder.
folder=Path(os.environ["APPDATA"])/"Adobe/After Effects/26.2"
check_keys=not folder.exists()
if check_keys:
    (folder/"aeks").mkdir(parents=True)
    (folder/"aeks/Probe-keys.txt").write_text("CompSettings=(F5)")
    (folder/"Adobe After Effects 26.2 Prefs.txt").write_text('["General Section"]\r')
    (folder/"Adobe After Effects 26.2 Prefs-indep-general.txt").write_text('["General Section"]\r\t"Shortcut File Location" = "Probe-keys.txt"\r')
old=unsigned("1")
bad=[]
try:
    for block in (True,):
        try: probe(block)
        except Exception:
            traceback.print_exc()
            bad.append(block)
finally: unsigned(old)
assert not bad,bad
