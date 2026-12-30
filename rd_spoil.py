"""rd_spoil.py <good lines> <out>: the same with every kind of fault a file can have, 40,000 lines, always the same ones."""
import copy,json,random,sys
r=random.Random(77); good=[l.rstrip("\n") for l in open(sys.argv[1],encoding="utf-8")]; out=list(good)
class D(list): pass  # an object as pairs, so that keys may be twice and in any order
def load(s): return json.loads(s,object_pairs_hook=D)
def dump(x):
    if isinstance(x,D): return "{"+",".join(json.dumps(k,ensure_ascii=False)+":"+dump(v) for k,v in x)+"}"
    if isinstance(x,list): return "["+",".join(map(dump,x))+"]"
    return json.dumps(x,ensure_ascii=False)
def all_objects(x,o):
    if isinstance(x,D): o.append(x); [all_objects(v,o) for _,v in x]
    elif isinstance(x,list): [all_objects(v,o) for v in x]
    return o
OTHER=[None,True,0,-1,1.5,1e300,2**63,"", "x","normal",[],[1],[1,2],D(),D([("type","int"),("value",3)]),D([("value","a"),("type","string")])]
def other(): return copy.deepcopy(r.choice(OTHER))
while len(out)<40000:
    l=r.choice(good); kind,x=l[0],load(l[2:])
    for _ in range(r.choice((1,1,1,2,3))):
        o=r.choice(all_objects(x,[]))
        if not o: continue
        i=r.randrange(len(o)); what=r.randrange(8)
        if what==0: del o[i]
        elif what==1: r.shuffle(o)
        elif what==2: o.reverse()
        elif what==3: o[i]=(o[i][0],other())
        elif what==4: o.insert(r.randrange(len(o)+1),(o[i][0],copy.deepcopy(r.choice([o[i][1],other()]))))
        elif what==5: o.insert(r.randrange(len(o)+1),(r.choice(["new","kind","font","type","value","name"]),other()))
        elif what==6: o[i]=(o[i][0]+r.choice(["s"," ","_"]),o[i][1])
        else: o[i],o[-1]=o[-1],o[i]
    s=dump(x)
    if r.random()<.06: k=r.randrange(1,len(s)); s=s[:k] if r.random()<.5 else s[:k]+r.choice('{}[]",:0x')+s[k+1:]
    if "\n" not in s and s: out.append(kind+" "+s)
open(sys.argv[2],"w",encoding="utf-8").write("\n".join(out)+"\n")
