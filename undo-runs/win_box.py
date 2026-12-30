"""win_box.py <bae.exe> <folder>: File > Save As in BAE's real window on Windows, with real keys and a real mouse: the box "Without Edit History" (in Chinese).
Only for a computer nobody uses. Run it in the repository."""
import ctypes as C,ctypes.wintypes as W,os,re,shutil,sys,time,zipfile
sys.path[:0]=[os.path.abspath("tools/windows"),os.path.dirname(os.path.abspath(__file__))]
sys.stdout.reconfigure(encoding="utf-8",errors="replace")
from bae_window import CTRL,ENTER,ESC,SHIFT,Results,U,click,open_project,press,start,until,write
from mcpc import Mcp
exe,out=map(os.path.abspath,sys.argv[1:3]); shutil.rmtree(out,ignore_errors=True); D=os.path.join(out,"film"); os.makedirs(D); film=os.path.join(D,"Film.bae"); os.environ["BAE_LANG"]="zh"
S=705600000; m=Mcp(exe,film,"mei",root=True,create=True); c=m("comp_create",name="Film",width=320,height=180,fps=25,duration=S)["output"]["path"]
l=m("layer_create",comp=c,kind="solid",name="Box",color=[1,0,0,1])["output"]["path"]; m("attr_set",path=l,attr="comment",value={"type":"string","value":"CoveredByTheAgent"})
g=m("comp_create",name="DeletedCompName",width=320,height=180,fps=25,duration=S)["output"]["path"]; m("prim_delete",path=g); m.close()
m=Mcp(exe,film,"gehilfe"); m("attr_set",path=l,attr="comment",value={"type":"string","value":"seen"}); m.close()
r=Results(); bae=start(exe,out,{"previews.cache_frames_when_idle":False}); bae.prepared(); open_project(bae,film); BOX="不带编辑历史"; ALT,DOWN,UP=0x12,0x28,0x26
def inside(dialog):
    found=[]
    def each(w,_):
        k,t,b=C.create_unicode_buffer(100),C.create_unicode_buffer(300),W.RECT(); U.GetClassNameW(w,k,100); U.SendMessageW(w,0x0D,300,t); U.GetWindowRect(w,C.byref(b))
        found.append(dict(w=w,kind=k.value,text=t.value,on=bool(U.IsWindowEnabled(w)),seen=bool(U.IsWindowVisible(w)),checked=U.SendMessageW(w,0xF0,0,0) if k.value=="Button" else None,at=((b.left+b.right)//2,(b.top+b.bottom)//2))); return True
    U.EnumChildWindows(dialog,C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(each),0); return found
def box(): return next((x for x in inside(bae.dialog()) if x["kind"]=="Button" and BOX in x["text"]),None) if bae.dialog() else None
def ask():
    bae.front(); press(CTRL,SHIFT,ord("S")); d=until(bae.dialog,30,"the Save As window"); time.sleep(1.5); return d
def kind(at):
    """The file type at that place in the list: the first Down opens it, Enter takes what is marked."""
    press(ALT,ord("T")); time.sleep(.4); press(DOWN); time.sleep(.5); press(0x24); time.sleep(.3)
    for _ in range(at): press(DOWN); time.sleep(.3)
    press(ENTER); time.sleep(.8); print("  file type:",[x["text"] for x in inside(bae.dialog()) if x["kind"]=="ComboBox"])
def name(text): press(ALT,ord("N")); time.sleep(.3); press(CTRL,ord("A")); write(text); time.sleep(.4)
def gone(): return until(lambda: not bae.dialog(),15,None)
def there(f): return until(lambda: os.path.isfile(f) and os.path.getsize(f),40,None)
def text(p): z=zipfile.ZipFile(p); return " ".join(z.namelist())+" ".join(z.read(n).decode("latin1") for n in z.namelist())
files=lambda: sorted(f for f in os.listdir(D) if not f.startswith("."))
try:
    d=ask(); print([(x["kind"],x["text"][:40],x["on"]) for x in inside(d) if x["seen"] and x["text"]][:40]); bae.shot("dialog"); b=box()
    r.add(b and b["checked"]==0 and b["on"],f"the box is there, not checked: {b}"); kind(2); b=box(); bae.shot("aep"); r.add(b and not b["on"],f".aep: the box is greyed: {b}")
    kind(1); b=box(); r.add(b and b["on"],".baez: it can be checked again"); click(*b["at"]); b=box(); r.add(b["checked"]==1,"a click checks it"); was=files(); press(ESC); r.add(gone() and files()==was,"Esc: nothing is written")
    ask(); b=box(); r.add(b["checked"]==0,"asked again it is not checked"); kind(1); click(*box()["at"]); name("Weg"); bae.shot("checked"); size=os.path.getmtime(film); press(ENTER); f=os.path.join(D,"Weg.baez")
    r.add(there(f),f"checked, saved as .baez: {files()}"); time.sleep(3); bae.shot("said"); t=text(f); left=[w for w in("CoveredByTheAgent","gehilfe","DeletedCompName") if w in t]; r.add(not left and "seen" in t,f"in it is what is seen and nothing else: {left}")
    r.add(os.path.getmtime(film)==size,"the open project's file is untouched")
    ask(); name("Weg2"); click(*box()["at"]); press(ALT,ord("S")); f=os.path.join(D,"Weg2.bae"); r.add(there(f) and "gehilfe" not in text(f),f"checked, saved as .bae: {files()}"); time.sleep(2); bae.shot("said_bae")
    ask(); name("Normal"); press(ENTER); f=os.path.join(D,"Normal.bae"); r.add(there(f) and "gehilfe" in text(f),f"not checked: Save As as ever, with the history: {files()}"); time.sleep(2); bae.shot("normal")
except BaseException: bae.shot("stopped"); bae.process.kill(); raise
r.end(bae)
