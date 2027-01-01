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

html="""<!doctype html><meta charset=utf-8><style>body{margin:0;background:#1c718b;color:white;}
button{color:white;background:#1c718b;width:100%;height:20vh;font-size:16px;border:0;outline:0;}</style>
<script>
const dir=DIR;
function mark(name,value){cep.fs.writeFile(dir+'/'+name+'.txt',String(value));}
function run(src,reply){window.__adobe_cep__.evalScript(src, reply);}
let last='';
window.__adobe_cep__.registerKeyEventsInterest(JSON.stringify([{keyCode:/Mac/.test(navigator.platform)?0:65}]));
window.addEventListener('focus',()=>mark(last+'-focus','focused'));
window.addEventListener('blur',()=>mark(last+'-focus','blurred'));
window.addEventListener('keydown',e=>{mark(last+'-key',e.key);});
function hit(n){
 last=n;
 mark(n+'-click',n);
 function reply(a){mark(n+'-reply',a);}
 if(n=='file') reply(JSON.stringify(cep.fs.showOpenDialog(false,false,'Test opening',dir,['txt'])));
 if(n=='save') reply(JSON.stringify(cep.fs.showSaveDialogEx('Test saving',dir,['txt'],'existing.txt','Text')));
 if(n=='alert') run("alert('Panel notice'); 'done'",reply);
 if(n=='error') run("// Test\\nthrow new Error('Panel exception');",reply);
 if(n=='prompt') run("app.project.items.addComp('Test',64,64,1,1,25);app.project.close(CloseOptions.PROMPT_TO_SAVE_CHANGES);",reply);
}
</script>
<button onclick="hit('file')">Open</button><button onclick="hit('save')">Save</button><button onclick="hit('alert')">Alert</button><button onclick="hit('error')">Throw</button><button onclick="hit('prompt')">Save changes</button>
<script>mark('ready','ok');</script>"""

def content(out, name, box):
    from PIL import Image
    im=Image.open(out/(name+'.png')).convert('RGB')
    start=Image.open(out/'start.png').convert('RGB')
    light=ring=0
    for y in range(box[1]+2,box[3]-2):
        for x in range(box[0]+2,box[2]-2):
            if start.getpixel((x,y))!=color: continue
            r,g,b=im.getpixel((x,y))
            if min(r,g,b)>115: light+=1
            if b>180 and b-r>80 and g>80: ring+=1
    print("RESULT",name,"text",light,"ring",ring,flush=True)
    return light>35 and ring>35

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
        missed=[]
        for i,name in enumerate(['file','save','alert','error','prompt']):
            if i not in (2,3): continue
            a,b,c,d=box
            tap(a+25, b+int((d-b)*(i+.5)/5))
            time.sleep(3)
            bounds,n=shot(name)
            if not content(out,name,box): missed.append(name+"-unpainted")
            if name in ['alert','error','prompt'] and count-n<=0:
                time.sleep(4)
                _,later=shot(name+'-late')
                print(kind,name,'late coverage',count-later,'reply',said(name+'-reply'),flush=True)
            print(kind,name,'click',said(name+'-click'),'foreground and owner',focus(),'covered',count-n,flush=True)
            send("Esc" if name in ['file','save','prompt'] else 'Enter')
            time.sleep(3)
            send('A')
            time.sleep(1.3)
            print(kind,name,'after',focus(),'key',said(name+'-key'),'focus event',said(name+'-focus'),'reply',said(name+'-reply')[:100],flush=True)
            box,_=shot(name+"-back")
            if said(name+'-click')!=name or said(name+'-key').lower()!='a': missed.append(name)
            if name in ['alert','error','prompt'] and count-n<=0: missed.append(name+'-covered')
            assert box,name
        assert not missed,missed
    finally:
        process.kill()
        process.wait(15)

if win: old=unsigned("1")
else:
    import subprocess
    subprocess.run(["defaults","write","com.adobe.CSXS.12","PlayerDebugMode","1"],check=True)
fail=False
for kind in ['panel','modal']:
    try: probe(kind)
    except Exception:
        import traceback
        traceback.print_exc()
        fail=True
if win: unsigned(old)
assert not fail
