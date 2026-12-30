"""leaks.py <bae>: what a package of that version says beyond what is seen. Found is proof; not found is none (documents are compressed)."""
import base64,os,shutil,sys,zipfile
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))+"/../ex")
from mcpc import Mcp
exe=sys.argv[1]; d=sys.argv[2] if len(sys.argv)>2 else "/tmp/leaks"; shutil.rmtree(d,ignore_errors=True); os.makedirs(d+"/home")
os.environ["HOME"]=d+"/home"; os.environ["BAE_HOME"]=d+"/home/bae"
S=705600000; V=lambda t,v:{"type":t,"value":v}; f=d+"/Film.bae"
a=Mcp(exe,f,"annkathrin",root=True,create=True)
film=a("comp_create",name="Film",width=160,height=90,fps=25,duration=2*S)["output"]["path"]
mk=lambda n:a("layer_create",comp=film,kind="solid",name=n,color=[1,0,0,1])["output"]["path"]
box,plain=mk("Box"),mk("Plain"); gone=a("comp_create",name="DeletedLayerName",width=160,height=90,fps=25,duration=S)["output"]["path"]
a("attr_set",path=plain,attr="comment",value=V("string","OldValueReplacedByMe")); a("attr_set",path=plain,attr="comment",value=V("string","fine"))
a("attr_set",path=box,attr="comment",value=V("string","CoveredByTheAgent"))
a("attr_set_expression",path=box,attr="transform:rotation",source='// from /Users/me/Expr/a.jsx\n5')
a("prim_set_references",path=plain,references=[{"project":"/Users/me/RefProject/other.bae","prim":"/comps/x"}])
a.close()
c=Mcp(exe,f,"claude"); c("attr_set",path=box,attr="comment",value=V("string","seen")); c("attr_set",path=gone,attr="name",value=V("string","AgentSaidOfDeleted")); c.close()
a=Mcp(exe,f,"annkathrin",root=True); a("prim_delete",path=gone); r=a("package_pack",output=d+"/Out.baez",project=f); a.close()
want=["DeletedLayerName","OldValueReplacedByMe","CoveredByTheAgent","AgentSaidOfDeleted","me/Expr","me/RefProject","claude","annkathrin"]
def look(p):
    z=zipfile.ZipFile(p); e={n:z.read(n) for n in z.namelist()}
    print(os.path.basename(p),{n:len(b) for n,b in e.items()},"comment",z.comment[:20])
    found=[]
    for w in want:
        hit=[n for n,b in e.items() if w.encode() in b or w in n or (n.endswith("json") and w in b.decode())]
        print("  %-22s %s"%(w,", ".join(hit) or "-")); found+=[w]*bool(hit)
    return found
look(f); left=look(d+"/Out.baez"); left=[w for w in left if w!="me/Expr"]; print("OK     nothing left but what the user wrote" if not left else "WRONG  left: %s"%left)
