"""together.py <folder> <name>=<bae> ...: two versions have one project open at once and take turns; what both did is there at the end."""
import itertools,os,subprocess,sys,time
from exchange import layers,out,V,S
from mcpc import Mcp
def run(f,x,y,ex,ey):
    for g in (f,):
        if os.path.exists(g): os.remove(g)
    bad=[]; m=Mcp(ex,f,"ann",root=True,create=True); film=m("comp_create",name="Film",width=160,height=90,fps=25,duration=2*S)["output"]["path"]
    L=m("layer_create",comp=film,kind="null",name="Both")["output"]["path"]; m.close()
    if os.environ.get("NOHIST"): c=f[:-4]+"-clean.bae"; subprocess.run([os.environ["NOHIST"],"write",f,c],check=True,stdout=subprocess.DEVNULL); os.replace(c,f)
    a=Mcp(ex,f,"ann",root=True); b=Mcp(ey,f,"ben",root=True); c=Mcp(ey,f,"claude")
    a("attr_set",path=L,attr="transform:opacity",value=V("float",10)); b("attr_set",path=L,attr="transform:rotation",value=V("float",20)); c("attr_set",path=L,attr="comment",value=V("string","claude"))
    a("layer_create",comp=film,kind="null",name="Ann"); b("layer_create",comp=film,kind="null",name="Ben"); c("layer_create",comp=film,kind="null",name="Claude")
    b("attr_set",path=L,attr="transform:opacity",value=V("float",99)); b("history_undo"); a("attr_set",path=L,attr="transform:rotation",value=V("float",98)); a("history_undo")
    for s in (a,b,c): s.close()
    for n,e in ((x,ex),(y,ey)):
        l=layers(out(e,f)); g=l.get("Both",{}); got={k:(g.get(k) or {}).get("value",{}).get("value") for k in ("transform:opacity","transform:rotation","comment")}
        want={"transform:opacity":10,"transform:rotation":20,"comment":"claude"}
        if got!=want: bad.append("read by %s: %s"%(n,got))
        missing={"Ann","Ben","Claude"}-set(l)
        if missing: bad.append("read by %s: no layer %s"%(n,sorted(missing)))
    return bad
if __name__=="__main__":
    folder=sys.argv[1]; os.makedirs(folder,exist_ok=True); v=dict(a.split("=",1) for a in sys.argv[2:]); wrong=0
    for x,y in itertools.permutations(v,2):
        if "new" in v and "new" not in (x,y): continue
        try: bad=run(os.path.join(folder,"both-%s-%s.bae"%(x,y)),x,y,v[x],v[y])
        except SystemExit as e: bad=["STOPPED: %s"%e]
        wrong+=bool(bad); print("OK    " if not bad else "WRONG ","open at once: %s (Ann), %s (Ben, Claude)"%(x,y))
        for b in bad: print("      ",b)
    print("DONE, wrong:",wrong)
