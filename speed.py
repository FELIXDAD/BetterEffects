#!/usr/bin/env python3
"""Two releases of BAE on the same scenes, one program at a time: what starting, the first frame and every further frame take.

    python speed24.py --old 0.2.3=C:/x/bae.exe --new 0.2.4=C:/y/bae.exe --scenes E:/bae-test/gpt/scenes --out D:/AITEMP/bae-speed024
    ... --check          says which scenes and programs are there and how full the card is, and draws nothing
    ... --prepare        once, before: each version reads the plug-ins of the computer into settings of its own (30 s each, one frame); without it the
                         comparison refuses, as each start would do that

Every scene is drawn old, new, new, old (the next one new, old, old, new): two rounds of each, nothing to warm up. The frames go into JPEG files, and when each
of them was written says when it was done:
  start       from the start of the program until it begins with the first frame
  first       that frame
  further     every one after the fifth, on average; and in the middle (a plug-in's processes hand over several at once: the average counts)
At most --seconds in all (240). A scene that no longer fits is left out and said. Nothing is drawn while others hold more than 55 % of the card or another
bae runs; everything stops when the card has less than 4000 MB left, the system less than 12000 MB to commit, or with more than 10 plug-in processes.
Only --out is written; only programs started here are ended. Standard library only."""
# (Nothing here may ask WMI: Python's platform module does on Windows, and with WMI broken it hangs. 12-29.)
import argparse,ctypes,hashlib,json,os,pathlib,re,shutil,statistics,subprocess,sys,threading,time
WIN=os.name=="nt"; EXE=".exe" if WIN else ""
# name, frames, seconds its four runs take at most; the ones that were slower in 0.2.3 first
SCENES=[("uhd_plain200",48,16),("uhd_blur200",20,24),("uhd_nest200",40,18),("uhd_mask200",40,20),("sap_warp_1080",48,26),("sap_glow_720",48,24),("uhd_style200",40,20),("hd_bevel200",16,16),("hd_outerglow200",16,16),
        ("hd_small200_sglow",40,24),("hd_h264_loop3",60,14),("4k_h264",48,16),("uhd_text200",40,18),("uhd_3d_6mesh_light",48,16),("hd_small200",60,12),("uhd_pics40",12,24),("uhd_2shots40",24,30),("uhd_fourcolor24",40,16),("uhd_text50",40,16)]
SHOTS={"uhd_2shots40":12}   # the frame its second shot begins with: 40 pictures nothing read before
SAFE=[]   # --safe: started without the plug-ins of the computer
PLAYS="uhd_play40"          # what --window plays: 2.5 s of a few layers, then 2 s of 40 pictures

def find(folder,label):
    """The project and comp of a scene: a project of its name, else a comp of hd.bae or uhd.bae. (One lies beside this script, in scenes.)"""
    folder=pathlib.Path(folder).resolve(); own=sorted(folder.rglob(label+".bae"))+sorted((pathlib.Path(__file__).resolve().parent/"scenes").rglob(label+".bae"))
    if own: return own[-1],label
    size,_,comp=label.partition("_"); shared=sorted(folder.rglob(size+".bae"))
    return (shared[0],comp) if shared and comp else None

class Guard:
    """Looks at the graphics card, the memory and the processes all the time; `stop` says why nothing may go on."""
    def __init__(self,limits=True,cap=None,commit=12000):
        self.cap=cap; self.least=commit   # (operations, 12-30: MB of the whole card, everybody's together, and MB that can still be committed)
        self.card=None; self.commit=None; self.runners=0; self.stop=None; self.limits=limits; self.over=False; self.top=[0,0,1<<40]; self.ready=threading.Event(); self.smi=None
        if WIN or shutil.which("nvidia-smi"):
            try: self.smi=subprocess.Popen(["nvidia-smi","--query-gpu=memory.used,memory.total,utilization.gpu","--format=csv,noheader,nounits","-lms","300"],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,creationflags=0x08000000 if WIN else 0); threading.Thread(target=self.read,daemon=True).start()
            except OSError: self.smi=None
        threading.Thread(target=self.look,daemon=True).start()
    def read(self):
        for line in self.smi.stdout:
            n=re.findall(r"\d+",line)
            if len(n)>=2: self.card=(int(n[0]),int(n[1]),int(n[2]) if len(n)>2 else 0); self.ready.set()
    def look(self):
        while not self.over:
            self.commit=commit_left(); self.runners=count("bae-aex-runner"+EXE)
            if self.card: self.top[0]=max(self.top[0],self.card[0])
            self.top[1]=max(self.top[1],self.runners); self.top[2]=min(self.top[2],self.commit or self.top[2])
            if self.limits and not self.stop:
                if self.card and self.cap and self.card[0]>=self.cap: self.stop=f"the card has {self.card[0]} MB in use, {self.cap} is the limit"
                elif self.card and self.card[1]-self.card[0]<4000: self.stop=f"the card has only {self.card[1]-self.card[0]} MB left"
                elif self.commit is not None and self.commit<(self.least if WIN else 0): self.stop=f"only {self.commit} MB left to commit"
                elif self.runners>10: self.stop=f"{self.runners} plug-in processes"
            time.sleep(.1)
    def new_run(self): self.top=[0,0,1<<40]
    def close(self):
        self.over=True
        if self.smi: self.smi.kill()

def commit_left():
    if not WIN: return None
    class M(ctypes.Structure): _fields_=[("size",ctypes.c_ulong),("load",ctypes.c_ulong)]+[(n,ctypes.c_ulonglong) for n in "tp ap tf af tv av ax".split()]
    m=M(); m.size=ctypes.sizeof(M)
    return m.af>>20 if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m)) else None

def count(name):
    """How many processes of that name there are."""
    if not WIN: return len(subprocess.run(["/usr/bin/pgrep","-x",name],capture_output=True,text=True).stdout.split())
    from ctypes import wintypes as w
    class P(ctypes.Structure): _fields_=[("size",w.DWORD),("usage",w.DWORD),("pid",w.DWORD),("heap",ctypes.c_size_t),("module",w.DWORD),("threads",w.DWORD),("parent",w.DWORD),("prio",w.LONG),("flags",w.DWORD),("exe",w.WCHAR*260)]
    k=ctypes.windll.kernel32; k.CreateToolhelp32Snapshot.restype=w.HANDLE; s=k.CreateToolhelp32Snapshot(2,0); p=P(); p.size=ctypes.sizeof(P); n=0
    k.Process32FirstW.argtypes=k.Process32NextW.argtypes=[w.HANDLE,ctypes.POINTER(P)]; k.CloseHandle.argtypes=[w.HANDLE]; ok=k.Process32FirstW(s,ctypes.byref(p))
    while ok: n+=p.exe.lower()==name.lower(); ok=k.Process32NextW(s,ctypes.byref(p))
    k.CloseHandle(s); return n

def play(exe,project,comp,seconds,home,guard):
    """Plays the comp in the program's own window; what the program says of it."""
    env=dict(os.environ,BAE_HOME=str(home),BAE_PLAY_REPORT=str(seconds),BAE_PLAY_COMP=comp,BAE_PLAY_FULL="1"); began=time.time(); guard.new_run()
    p=subprocess.Popen([str(exe),str(project)],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env,cwd=str(pathlib.Path(exe).parent)); why=None
    while p.poll() is None and not why:
        time.sleep(.1); why=guard.stop or ("longer than 45 s" if time.time()-began>45 else None)
    if why: p.kill(); p.wait(); return "stopped, "+why
    said=p.stdout.read().decode("utf-8","replace")
    if "play report" not in said:
        logs=sorted((home/"logs").glob("*.log"),key=lambda f:f.stat().st_mtime); said=logs[-1].read_text("utf-8","replace") if logs else ""
    m=re.findall(r"play report: (.*)",said); return (m[-1].strip() if m else f"said nothing, exit code {p.returncode}")+f" | card at most {guard.top[0]} MB"

def draw(exe,project,comp,frames,out,home,guard,most):
    """One run. What it took, or why there is nothing."""
    # (A folder of its own: plug-in processes that are ending still hold the last one.)
    shutil.rmtree(out,ignore_errors=True); out=out.with_name(f"run-{time.time_ns()}"); out.mkdir(parents=True); guard.new_run()
    env=dict(os.environ,BAE_HOME=str(home),TEMP=str(out),TMP=str(out)); env.pop("BAE_AEX_RUNNERS",None)
    with open(out/"said.json","wb") as said,open(out/"err.txt","wb") as err:
        began=time.time(); p=subprocess.Popen([str(exe),*SAFE,"render",str(project),"--comp",comp,"--frames",f"0-{frames-1}","-o",str(out/"f_####.jpg"),"--json"],stdout=said,stderr=err,env=env,cwd=str(pathlib.Path(exe).parent),creationflags=0x4000 if WIN else 0)
        why=None
        while p.poll() is None:
            time.sleep(.05); why=guard.stop or (f"longer than {most:.0f} s" if time.time()-began>most else None)
            if why: p.kill(); p.wait(); break
    if why: return {"ended":why}
    try: j=json.loads((out/"said.json").read_text("utf-8-sig"))
    except ValueError: return {"ended":f"exit code {p.returncode}: "+(out/"err.txt").read_text("utf-8","replace").strip()[-200:].replace("\n"," / ")}
    done=sorted(f.stat().st_mtime for f in out.glob("f_*.jpg"))
    if len(done)!=frames: return {"ended":f"{len(done)} of {frames} frames"}
    pictures=hashlib.sha256(b"".join(hashlib.sha256(f.read_bytes()).digest() for f in sorted(out.glob("f_*.jpg")))).hexdigest()
    zero=done[-1]-j["total_ms"]/1000; k=min(4,frames-2); steps=[1000*(b-a) for a,b in zip(done[k:],done[k+1:])]
    shot=SHOTS.get(comp,0); shot=shot if shot<frames-1 else 0
    return {**({"shot":j["frames"][shot]["render_ms"],"shot_after":statistics.median(f["render_ms"] for f in j["frames"][shot+1:])} if shot else {}),"pictures":pictures,"start":1000*(zero-began),"first":1000*(done[0]-zero),"further":1000*(done[-1]-done[k])/(frames-1-k),"middle":statistics.median(steps),"steps":[round(s,2) for s in steps],"stages":j["stages"],"total_ms":j["total_ms"],
            "render_ms":[round(f["render_ms"],2) for f in j["frames"]],"failed":[str(x) for x in (j.get("failed_effects") or [])+(j.get("failed_footage") or [])],"card_mb":guard.top[0],"plug_in_processes":guard.top[1],"commit_left_mb":guard.top[2] if guard.top[2]<1<<40 else None}

def table(result,old,new):
    """What everybody reads: each round, and what is slower in both."""
    lines=[f"{'':21}{'start, ms':>25} {'first frame, ms':>27} {'every further frame, ms':>33}",f"{'':21}{old:>12} {new:>12} {old:>13} {new:>13} {old:>16} {new:>16}"]; slower=[]; pics=[]
    for s in result["scenes"]:
        r={v:[x for x in s["runs"] if x["version"]==v and "further" in x] for v in (old,new)}
        if not all(r.values()): lines.append(f"{s['label']:21}"+"; ".join(dict.fromkeys(x["ended"] for x in s["runs"] if "ended" in x)) if s["runs"] else f"{s['label']:21}{s['why']}"); continue
        both=lambda v,k,n=0:" ".join(f"{x[k]:.{n}f}" for x in r[v]); mean=lambda v,k:statistics.mean(x[k] for x in r[v]); notes=[]
        for k,name in (("start","start"),("first","first frame"),("further","further frames")):
            a,b=[x[k] for x in r[old]],[x[k] for x in r[new]]; more=mean(new,k)/max(mean(old,k),1e-9)-1
            if more>.03 and min(b)>max(a) and (k=="further" or mean(new,k)-mean(old,k)>15): slower.append(f"{s['label']}: {name} {100*more:+.0f} % ({' '.join(f'{x:.1f}' for x in a)} -> {' '.join(f'{x:.1f}' for x in b)} ms)")
        failed=sorted({f for v in r.values() for x in v for f in x["failed"]})
        lines.append(f"{s['label']:21}{both(old,'start'):>12} {both(new,'start'):>12} {both(old,'first'):>13} {both(new,'first'):>13} {both(old,'further',1):>16} {both(new,'further',1):>16} {100*(mean(new,'further')/mean(old,'further')-1):+5.0f} %"+(f"  processes {max(x['plug_in_processes'] for x in r[old])}/{max(x['plug_in_processes'] for x in r[new])}" if any(x['plug_in_processes'] for v in r.values() for x in v) else "")+(f"  LEFT OUT: {failed}" if failed else ""))
        seen={v:{x["pictures"] for x in r[v]} for v in (old,new)}; same=seen[old]==seen[new] and len(seen[new])==1; pics.append((s["label"],"the same" if same else "each version differs from itself, too" if len(seen[old])>1 or len(seen[new])>1 else "NOT THE SAME"))
        if s["label"] in SHOTS: lines.append(f"{'':21}drawing its second shot's first frame ({SHOTS[s['label']]}): {both(old,'shot')} -> {both(new,'shot')} ms, each one after it {both(old,'shot_after',1)} -> {both(new,'shot_after',1)} ms")
    lines+=["","Slower in every round, by more than 3 % (starting and first frames also by more than 15 ms):"]+(slower or ["nothing"])+["","Pictures (all frames, as files): "+"; ".join(f"{a}: {b}" for a,b in pics)]
    return "\n".join(lines+["","A difference smaller than what the rounds of one version differ says nothing."])

def main():
    a=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter); A=a.add_argument
    A("--old",required=True,metavar="NAME=PROGRAM"); A("--new",required=True,metavar="NAME=PROGRAM"); A("--scenes",required=True); A("--out",required=True); A("--seconds",type=float,default=240); A("--rounds",type=int,default=2); A("--safe",action="store_true"); A("--only",help="names, with commas"); A("--window",action="store_true",help="play one comp in the program's window instead, under a minute"); A("--list",help="a JSON file of [name, project, comp, frames, seconds] instead"); A("--check",action="store_true"); A("--prepare",action="store_true"); A("--cap",type=int,help="MB of the card in use, by everybody: stops there"); A("--commit",type=int,default=12000,help="MB that must stay to be committed"); A("--one-error",action="store_true",help="the first run that does not end well stops everything")
    a=a.parse_args(); SAFE[:]=["--safe-mode"] if a.safe else []; (old,oe),(new,ne)=a.old.split("=",1),a.new.split("=",1); exe={old:pathlib.Path(oe).resolve(),new:pathlib.Path(ne).resolve()}; out=pathlib.Path(a.out).resolve(); home={v:out/f"home-{v}" for v in exe}; say=lambda *x:print(*x,flush=True)
    if a.list: todo=[(n,(pathlib.Path(p).resolve(),c),f,s) for n,p,c,f,s in json.loads(pathlib.Path(a.list).read_text())]
    else: todo=[(n,find(a.scenes,n),f,s) for n,f,s in SCENES]
    if a.only: only=a.only.split(","); todo=sorted((t for t in todo if t[0] in only),key=lambda t:only.index(t[0]))   # (in the order they are named: small ones first)
    missing=[str(e) for e in exe.values() if not e.exists()]; guard=Guard(cap=a.cap,commit=a.commit); guard.ready.wait(5 if guard.smi else 0); time.sleep(.3)
    for n,where,f,s in todo: say(f"{n:21}"+(f"{where[0]}  comp {where[1]}, {f} frames" if where else "NOT THERE"))
    say(f"card: {guard.card[0]} of {guard.card[1]} MB used, {guard.card[2]} % busy" if guard.card else "card: not known",f"| {guard.commit} MB left to commit | bae running: {count('bae'+EXE)} | plug-in processes: {guard.runners}")
    no=None
    if missing: no="not there: "+", ".join(missing)
    elif WIN and not guard.card: no="nvidia-smi says nothing about the card"
    elif guard.card and guard.card[0]>.55*guard.card[1]: no="others hold more than 55 % of the card"
    elif WIN and count("bae.exe"): no="another bae is running"
    elif guard.stop: no=guard.stop
    known=lambda v:a.safe or (home[v]/"cache"/"aex-plugins.json").exists()
    if a.prepare and not no:
        n,where,_,_=next(t for t in todo if t[1]); out.mkdir(parents=True,exist_ok=True)
        for v in exe:
            if known(v): say(f"{v}: is ready"); continue
            t=time.time(); r=draw(exe[v],where[0],where[1],2,out/"run",home[v],guard,120); say(f"{v}: "+("NOT READY, " if not known(v) else "ready, ")+f"{time.time()-t:.0f} s"+("; "+r["ended"] if "ended" in r else ""))
        shutil.rmtree(out/"run",ignore_errors=True); guard.close(); return
    if not no and not all(map(known,exe)):
        say("not prepared yet: "+", ".join(v for v in exe if not known(v))+" (--prepare)"); no=None if a.check else "not prepared"
    if no or a.check: guard.close(); say(f"nothing was drawn: {no}" if no else "ready"); sys.exit(2 if no else 0)
    if a.window:
        where=find(a.scenes,PLAYS); lines=[]
        for v in (old,new,new,old):
            if guard.stop: lines.append(f"stopped: {guard.stop}"); break
            lines.append(f"{v:8}"+play(exe[v],where[0],where[1],4.4,home[v],guard)); say(lines[-1])
        out.mkdir(parents=True,exist_ok=True); (out/"window.txt").write_text("\n".join(lines)+"\n","utf-8"); guard.close(); return
    out.mkdir(parents=True,exist_ok=True); began=time.time(); left=lambda:a.seconds-(time.time()-began)
    result={"date":time.strftime("%Y-%m-%d %H:%M"),"old":old,"new":new,"system":sys.platform,"card_before":guard.card,"scenes":[]}
    for i,(n,where,f,s) in enumerate(todo):
        entry={"label":n,"frames":f,"runs":[]}; result["scenes"].append(entry)
        if not where: entry["why"]="not there"; continue
        if guard.stop: entry["why"]=f"not drawn: stopped, {guard.stop}"; continue
        s=s*a.rounds/2
        if left()<s: entry["why"]=f"not drawn: {left():.0f} s left, it takes up to {s}"; continue
        for v in [v for k in range(a.rounds) for v in ((new,old) if (i+k)%2==0 else (old,new))]:
            r={"ended":"stopped, "+guard.stop} if guard.stop else draw(exe[v],where[0],where[1],f,out/"run",home[v],guard,max(1,min(s/a.rounds,left()-1)))
            if a.one_error and "ended" in r and not guard.stop: guard.stop=f"{n} by {v} at {time.strftime('%H:%M:%S')}: {r['ended']}"
            entry["runs"].append({"version":v,**r}); say(f"{time.time()-began:5.0f} s  {n:21}{v:8}"+(r["ended"] if "ended" in r else f"start {r['start']:6.0f}  first {r['first']:6.0f}  further {r['further']:7.1f}  middle {r['middle']:7.1f}  card {r['card_mb']} MB  processes {r['plug_in_processes']}"))
        (out/"speed.json").write_text(json.dumps(result,indent=1))
    shutil.rmtree(out/"run",ignore_errors=True); result["seconds"]=round(time.time()-began); guard.close(); text=table(result,old,new)
    (out/"speed.json").write_text(json.dumps(result,indent=1)); (out/"speed.txt").write_text(text+"\n","utf-8"); say("\n"+text); say(f"\n{result['seconds']} s"+(f"; stopped: {guard.stop}" if guard.stop else ""))
if __name__=="__main__": main()
