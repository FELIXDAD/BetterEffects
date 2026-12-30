"""exchange.py <folder> <name>=<bae> <name>=<bae> ...: each pair of versions passes one project to and fro.
One opens what the other saved, changes it, undoes a step, saves; everything both did has to be there each time, in both."""
import itertools,json,os,subprocess,sys,time
from concurrent.futures import ThreadPoolExecutor
from mcpc import Mcp
S=705600000
def V(t,v): return {"type":t,"value":v}
def out(exe,f):
    r=subprocess.run([exe,"--safe-mode","export-json",f],capture_output=True,text=True,timeout=120)
    if r.returncode: raise SystemExit("export-json: "+r.stderr[-500:])
    return json.loads(r.stdout)
def nothing(a):
    e=a.get("expression"); return isinstance(e,dict) and not e.get("enabled",True) and not e.get("source") and a.get("value") is None and not a.get("keyframes")
def layers(j):
    """What people see: by the name of a layer, its attributes."""
    all={}
    def walk(ts):
        for t in ts:
            s=t.get("spec") or t; a={k:v for k,v in (s.get("attrs") or {}).items() if not nothing(v)}
            if s.get("prim_type")=="Layer": all[(a.get("name") or {}).get("value",{}).get("value") or t["name"]]=a
            walk(t.get("children") or [])
    walk(j["prims"]); return all
class Case:
    def __init__(s,X,Y,folder,versions,agents):
        s.X,s.Y,s.v,s.agents,s.bad,s.log=X,Y,versions,agents,[],[]
        s.f=os.path.join(folder,"%s-%s-%s.bae"%(X,Y,"agent" if agents else "people")); s.want={}
        for f in (s.f,s.f+".x"):
            if os.path.exists(f): os.remove(f)
    def check(s,when):
        seen=[layers(out(s.v[n],s.f)) for n in (s.X,s.Y)]
        for (layer,attr),want in s.want.items():
            for n,l in zip((s.X,s.Y),seen):
                a=(l.get(layer) or {}).get(attr); is_=None
                if layer not in l: is_="no such layer"
                elif a is not None:
                    e=a.get("expression")
                    if e and e.get("enabled",True): is_=e["source"]
                    elif a.get("keyframes"): is_=len(a["keyframes"])
                    else: is_=(a.get("value") or {}).get("value")
                if is_!=want: s.bad.append("%s, read by %s: %s %s is %r, not %r"%(when,n,layer,attr,is_,want))
        same=seen[0]==seen[1]
        if not same: s.bad.append("%s: the two versions read different content"%when)
    def run(s):
        x,y=s.v[s.X],s.v[s.Y]; w=s.want
        a=Mcp(x,s.f,"ann",root=True,create=True)
        film=a("comp_create",name="Film",width=160,height=90,fps=25,duration=2*S)["output"]["path"]
        L={}
        for n,c in (("Old",[1,0,0,1]),("Box",[0,0,1,1]),("Reader",[0,1,0,1])): L[n]=a("layer_create",comp=film,kind="solid",name=n,color=c)["output"]["path"]
        half='thisComp.layer("%s").transform.opacity/2'
        a("attr_set",path=L["Old"],attr="transform:opacity",value=V("float",80)); a("attr_set_expression",path=L["Reader"],attr="transform:opacity",source=half%"Old")
        a("layer_set_parent",layers=[L["Box"]],parent=L["Old"])
        for t,v in ((0,0),(S,90)): a("key_set",path=L["Box"],attr="transform:rotation",time=t,keyframe={"value":V("float",v)})
        a.close()
        w.update({("Old","transform:opacity"):80,("Reader","transform:opacity"):half%"Old",("Box","transform:rotation"):2,("Box","parent"):L["Old"]})
        s.check("made by "+s.X)
        if os.environ.get("NOHIST"):
            c=s.f[:-4]+"-clean.bae"; subprocess.run([os.environ["NOHIST"],"write",s.f,c],check=True,stdout=subprocess.DEVNULL); os.replace(c,s.f); s.check("saved without its history")
        def turn(exe,who,mark,name,old):
            """A person and another one (an agent's own layer, or a second person) each do something, and undo a last step."""
            b=Mcp(exe,s.f,"ben" if mark%2 else "ann",root=True)
            b("layer_set_name",layer=L["Old"],name=name); b("attr_set",path=L["Old"],attr="transform:rotation",value=V("float",mark))
            b("attr_set",path=L["Old"],attr="transform:opacity",value=V("float",11)); b("history_undo"); b.close()
            for k in list(w):
                if k[0]==old: w[(name,k[1])]=w.pop(k)
            # (0.2.7 leaves the expressions that name it; since 0.2.8 they get the new name.)
            if who!="0.2.7":
                # (Here who writes the person's layer is an agent by name, too: it leaves another agent's layer.)
                for k in w: w[k]=half%name if w[k]==half%old and not (s.agents and k[0].startswith("Extra")) else w[k]
            w[(name,"transform:rotation")]=mark
            c=Mcp(exe,s.f,"claude",root=not s.agents)
            extra="Extra%d"%mark; e=c("layer_create",comp=film,kind="null",name=extra)["output"]["path"]
            c("attr_set",path=L["Box"],attr="transform:opacity",value=V("float",40+mark))
            c("key_set",path=L["Box"],attr="transform:rotation",time=mark*S//10,keyframe={"value":V("float",5)})
            c("attr_set_expression",path=e,attr="transform:rotation",source=half%name)
            c("attr_set",path=e,attr="comment",value=V("string","by "+who))
            c("attr_set",path=L["Reader"],attr="transform:rotation",value=V("float",77)); c("history_undo"); c.close()
            w.update({(extra,"transform:rotation"):half%name,(extra,"comment"):"by "+who,("Box","transform:opacity"):40+mark}); w[("Box","transform:rotation")]+=1
            s.check("%s changed it (%s)"%(who,"and its agent" if s.agents else "two people"))
        turn(y,s.Y,1,"New","Old"); turn(x,s.X,2,"Newer","New"); turn(y,s.Y,3,"Last","Newer")
        p=Mcp(x,s.f,"claude",root=not s.agents); p("attr_clear",path=L["Box"],attr="parent"); p.close()
        # (Up to 0.2.8 an agent that takes something away only withdraws what it had said itself.)
        if s.X=="new" or not s.agents: w[("Box","parent")]=None
        s.check("%s took the parent away"%s.X)
        if s.agents:
            d=Mcp(y,s.f,"ann",root=True); d("proposal_reject",sublayer="agent/claude"); d.close()
            for k in [k for k in w if k[0].startswith("Extra")]: del w[k]
            w[("Box","transform:opacity")]=None; w[("Box","transform:rotation")]=2; w[("Box","parent")]=L["Old"]
            s.check("%s rejected what the agent did"%s.Y)
        return s
def main():
    folder=sys.argv[1]; os.makedirs(folder,exist_ok=True); versions=dict(a.split("=",1) for a in sys.argv[2:]); t=time.time()
    new="new" if "new" in versions else None
    pairs=[(x,y) for x,y in itertools.permutations(versions,2) if not new or new in (x,y)]
    def one(p):
        c=Case(p[0],p[1],folder,versions,p[2])
        try: c.run()
        except SystemExit as e: c.bad.append("STOPPED: %s"%e)
        except Exception as e: c.bad.append("STOPPED: %r"%e)
        return c
    with ThreadPoolExecutor(3) as pool: cases=list(pool.map(one,[(x,y,a) for x,y in pairs for a in (True,False)]))
    for c in cases:
        print("%-6s made by %s, passed to and fro with %s, %s: %d things checked"%("OK" if not c.bad else "WRONG",c.X,c.Y,"with an agent's layer" if c.agents else "several people",len(c.want)))
        for b in c.bad[:12]: print("      ",b)
    print("DONE in %.0f s, wrong: %d of %d"%(time.time()-t,sum(1 for c in cases if c.bad),len(cases)))
if __name__=="__main__": main()
