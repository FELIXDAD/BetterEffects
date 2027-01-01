"""Handmade CEP probe for isolated GitHub desktop runners."""
from pathlib import Path
import json, os, sys, time
sys.path.insert(0,"tools/windows")
from extension_pages import make, where
from PIL import ImageGrab

exe,root = map(lambda arg:Path(arg).resolve(),sys.argv[1:3])
win = sys.platform == 'win32'
color=(28,113,139)
if win:
    import ctypes as C
    from bae_window import Bae, U, until
    from use_mouse import Mouse
    from panel_checks import unsigned
    from press_keys import press
    U.GetWindow.restype=C.c_void_p
    U.GetWindow.argtypes=[C.c_void_p,C.c_uint]
    U.GetForegroundWindow.restype=C.c_void_p
    def focus():
        front=U.GetForegroundWindow()
        return [front,U.GetWindow(front,4)]
else:
    sys.path.insert(0,"tools/mac")
    import docked_panel as mac
    from docked_panel import key, click, menu, osa, until
    def focus():
        return osa('ObjC.import("AppKit"); $.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier')

html="""<!doctype html><meta charset=utf-8><style>body{margin:28px;background:#1c718b;color:white;font:18px sans-serif}</style>
<h3>Panel API check</h3><div id="result">Reading…</div>
<script>
const dir=DIR;
function mark(name,value){cep.fs.writeFile(dir+'/'+name+'.txt',String(value));}
mark('ready','ok');
var start=performance.now();
var p=JSON.parse(window.__adobe_cep__.invokeSync("getMousePosition",""));
var jsx="var n=2,o={get key(){return n+1;},set key(x){n=x;}};o.key=11;var p=ScriptUI.environment.mousePosition;var pref=app.preferences;[o.key,p[0],p[1],pref.havePref('General Section','Shortcut File Location')?pref.getPrefAsString('General Section','Shortcut File Location'):'none'].join('|');";
window.__adobe_cep__.evalScript(jsx,function(a){
  const msg = JSON.stringify([p,a,Math.round(performance.now()-start)]);
  document.getElementById("result").textContent=msg;
  mark('answer',msg);
});
</script>"""

def probe(kind):
    out=root/kind
    home=out/"home"
    (home/"config").mkdir(parents=True)
    (out/"existing.txt").write_text("unchanged")
    folder=Path(make(str(home), {kind:color},' ',480))
    manifest=folder/'CSXS'/'manifest.xml'
    if kind=='modal':
        manifest.write_text(manifest.read_text().replace('<Type>Panel','<Type>ModalDialog'))
    (folder/(kind+".html")).write_text(html.replace("DIR",json.dumps(str(out))),encoding="utf-8")
    (home/'config'/'preferences.json').write_text(json.dumps({"kind":"bae-preferences","version":1,"data":{"startup_repair.enable_home_screen":False,"appearance.language":"en","previews.cache_frames_when_idle":False,"scripting_expressions.allow_scripts_to_write_files":True}}))
    def said(name):
        p=out/(name+'.txt')
        return p.read_text(encoding="utf-8") if p.is_file() else '-'
    if win:
        (home/'cache').mkdir(exist_ok=True)
        (home/'cache'/'cep').write_text('blocked')
        os.environ['HOME']=str(home)
        bae=Bae(str(exe),str(out),home=str(home))
        process=bae.process
    else:
        import subprocess
        own=home/'user'
        (own/'Documents').mkdir(parents=True)
        process=subprocess.Popen([str(exe),"--log","info"], stdout=(out/'bae.txt').open('w'), stderr=subprocess.STDOUT,env={**os.environ,"HOME":str(own),"BAE_HOME":str(home)})
        mac.ours.pid=process.pid
    try:
        if win:
            assert until(bae.endpoint,90,"endpoint")
            bae.prepared()
            bae.front()
            mouse=Mouse(bae,"")
            mouse.menu("Window","Extensions","Cover "+kind)
            def capture():
                return ImageGrab.grab().convert('RGB')
            def send(k):
                press(k)
            def tap(x,y):
                mouse.hand.click((x,y))
        else:
            time.sleep(23)
            osa(f'tell application "System Events" to tell (first process whose unix id is {process.pid}) to set frontmost to true', "AppleScript")
            time.sleep(1)
            menu("Window","Extensions","Cover "+kind)
            def capture():
                from PIL import Image
                s=out/'screen.png'
                subprocess.run(['screencapture','-x',str(s)],check=True)
                w=int(osa('ObjC.import("AppKit"); $.NSScreen.mainScreen.frame.size.width'))
                pic=Image.open(s).convert('RGB')
                return pic if pic.width==w else pic.resize((w,round(pic.height*w/pic.width)),0)
            def send(k):
                mac.KEYS['return']=36
                key({'Enter':'return','A':'a','Esc':'esc'}[k])
            tap=click
        assert until((out/"ready.txt").is_file,40,"loaded" if win else .4)
        time.sleep(2)
        def shot(name):
            im=capture()
            im.save(out/(name+'.png'))
            return where(im,color)
        box,count=shot('start')
        print(kind,box,count,focus(),flush=True)
        assert box and count>3000
        answer=said('answer')
        print('Replied',answer,flush=True)
        p,values,ms=json.loads(answer)
        assert all(isinstance(p[c],int) for c in ('x','y'))
        n,x,y,keys=values.split('|')
        assert n=='12' and int(x)==p['x'] and int(y)==p['y']
        if win: assert (home/'cache'/'cep').read_text()=='blocked'
    finally:
        process.kill()
        process.wait(15)

if win: old=unsigned("1")
else:
    import subprocess
    subprocess.run(["defaults","write","com.adobe.CSXS.12","PlayerDebugMode","1"],check=True)
fail=False
for kind in ['panel']:
    try: probe(kind)
    except Exception:
        import traceback
        traceback.print_exc()
        fail=True
if win: unsigned(old)
assert not fail
