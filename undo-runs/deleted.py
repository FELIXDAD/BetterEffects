"""deleted.py <folder> <name>=<bae> ...: two versions have one project open. One changes a layer, the other deletes it and undoes that:
the very layer is there again for both, with what was changed in it; then either changes it once more, and both read that."""
import itertools,json,os,sys
from exchange import layers,out,V,S
from mcpc import Mcp
O,R="transform:opacity","transform:rotation"
def run(f,x,y,ex,ey):
    """x deletes and undoes, y is there, too."""
    if os.path.exists(f): os.remove(f)
    bad=[]
    def need(ok,what):
        if not ok: bad.append(what)
    has=lambda t: any(l.strip().startswith("Layer (Layer solid)") for l in t.splitlines())
    def names(t): return [l.strip()[:90] for l in t.splitlines() if "Layer" in l and "stack" not in l][:6]
    m=Mcp(ex,f,"ann",root=True,create=True); film=m("comp_create",name="Film",width=160,height=90,fps=25,duration=2*S)["output"]["path"]
    L=m("layer_create",comp=film,kind="solid",name="Layer",color=[1,0,0,1])["output"]["path"]; m("attr_set",path=L,attr=O,value=V("float",80)); m.close()
    a=Mcp(ex,f,"ann",root=True); b=Mcp(ey,f,"ben",root=True)
    def look(s,n): s("layer_create",comp=film,kind="null",name=n); r=s("stage_describe",root=film); return r if isinstance(r,str) else json.dumps(r)
    b("attr_set",path=L,attr=R,value=V("float",20)); look(a,"A1")
    a("layer_delete",layers=[L]); gone=look(b,"B1"); need(not has(gone),"after the delete %s still has the layer"%y)
    a("history_undo"); look(a,"A2")
    there=look(b,"B2"); need(has(there),"after the undo the layer is not back at %s's while it is open: %s"%(y,names(there))); a.close(); b.close()
    def both(when,want):
        got=[layers(out(e,f)) for e in (ex,ey)]; need(got[0]==got[1],"%s: the two read different content"%when)
        for n,l in zip((x,y),got):
            here=[k for k in l if k.startswith("Layer")]; need(here==["Layer"],"%s, read by %s: layers %s"%(when,n,here))
            is_={k:(l.get("Layer",{}).get(k) or {}).get("value",{}).get("value") for k in want}; need(is_==want,"%s, read by %s: %s, not %s"%(when,n,is_,want))
    both("undone and saved",{O:80,R:20})
    c=Mcp(ey,f,"ben",root=True); c("attr_set",path=L,attr=O,value=V("float",33)); c.close(); both("%s changed it"%y,{O:33,R:20})
    d=Mcp(ex,f,"ann",root=True); d("attr_set",path=L,attr=R,value=V("float",44)); d.close(); both("%s changed it"%x,{O:33,R:44})
    return bad
if __name__=="__main__":
    folder=sys.argv[1]; os.makedirs(folder,exist_ok=True); v=dict(a.split("=",1) for a in sys.argv[2:]); wrong=0
    for x,y in itertools.permutations(v,2):
        if "new" in v and "new" not in (x,y): continue
        try: bad=run(os.path.join(folder,"deleted-%s-%s.bae"%(x,y)),x,y,v[x],v[y])
        except SystemExit as e: bad=["STOPPED: %s"%e]
        wrong+=bool(bad); print("OK    " if not bad else "WRONG ","%s deletes a layer and undoes it, %s has it open and has changed it"%(x,y))
        for b in bad: print("      ",b)
    print("DONE, wrong:",wrong)
