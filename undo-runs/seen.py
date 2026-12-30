"""seen.py <folder> <nohist> <name>=<bae> ...: a project saved without its history looks the same in each version, picture by picture."""
import os,subprocess,sys
from concurrent.futures import ThreadPoolExecutor
from exchange import layers,out,V,S
from mcpc import Mcp
def made(exe,f):
    if os.path.exists(f): os.remove(f)
    a=Mcp(exe,f,"ann",root=True,create=True); film=a("comp_create",name="Film",width=320,height=180,fps=25,duration=2*S)["output"]["path"]
    L=[a("layer_create",comp=film,kind="solid",name="L%d"%i,color=[i%2,i/6,1-i/6,1])["output"]["path"] for i in range(6)]
    for i,l in enumerate(L):
        a("attr_set",path=l,attr="transform:scale",value=V("vec3",[90-14*i,90-14*i,100])); a("attr_set",path=l,attr="transform:rotation",value=V("float",11*i))
        for t in (0,S,2*S): a("key_set",path=l,attr="transform:opacity",time=t,keyframe={"value":V("float",(37*i+t/S*30)%80+20)})
    a("attr_set_expression",path=L[3],attr="transform:rotation",source='thisComp.layer("L4").transform.rotation*2+time*40'); a.close()
    c=Mcp(exe,f,"claude"); c("attr_set",path=L[2],attr="transform:rotation",value=V("float",70)); c("attr_set",path=L[4],attr="transform:scale",value=V("vec3",[25,60,100]))
    c("layer_create",comp=film,kind="solid",name="ByTheAgent",color=[1,1,0,.7]); c.close()
    b=Mcp(exe,f,"ben",root=True); b("prim_delete",path=L[1]); b.close()
def pictures(exe,f,to):
    got=[]
    for n in (0,12,30,49):
        p="%s-%d.png"%(to,n); r=subprocess.run([exe,"--safe-mode","render",f,"--comp","Film","--frame",str(n),"-o",p],capture_output=True,text=True,timeout=300)
        if r.returncode: raise SystemExit("render %s: %s"%(f,(r.stderr or r.stdout)[-400:]))
        got.append(open(p,"rb").read())
    return got
if __name__=="__main__":
    folder,nohist=sys.argv[1:3]; os.makedirs(folder,exist_ok=True); v=dict(a.split("=",1) for a in sys.argv[3:]); wrong=0
    film=os.path.join(folder,"seen.bae"); made(v.get("new") or list(v.values())[-1],film); clean=[os.path.join(folder,"seen-clean."+e) for e in ("bae","baez")]
    for c in clean: subprocess.run([nohist,"write",film,c],check=True)
    def one(n):
        bad=[]; was=pictures(v[n],film,os.path.join(folder,n)); data=layers(out(v[n],film))
        if len(set(was))<3: bad.append("the pictures do not differ among themselves: nothing is shown")
        for c in clean:
            now=pictures(v[n],c,os.path.join(folder,n+c[-4:]))
            if now!=was: bad.append("%s: %d of %d pictures differ"%(os.path.basename(c),sum(a!=b for a,b in zip(was,now)),len(was)))
            if layers(out(v[n],c))!=data: bad.append("%s: other content"%os.path.basename(c))
        return n,bad
    with ThreadPoolExecutor(2) as pool: done=list(pool.map(one,v))
    for n,bad in done:
        wrong+=bool(bad); print("OK    " if not bad else "WRONG ","seen by %s: 8 pictures of the new files against the project's own"%n)
        for b in bad: print("      ",b)
    print("DONE, wrong:",wrong)
