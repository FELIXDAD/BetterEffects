import json,subprocess
class Mcp:
    """A session of `bae mcp <file>`; root=True writes the person's layer, else its own agent layer."""
    def __init__(s,exe,f,name,root=False,create=False):
        s.n=0; s.name=name
        a=[exe,"--safe-mode","mcp",f,"--name",name,"--permission","any-layer","--log","error"]+(["--create"] if create else [])
        s.p=subprocess.Popen(a,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
        s.ask("initialize",{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":name,"version":"1"}}); s.say("notifications/initialized",{})
        if root: s("sublayer_set_edit_target",id="root")
    def say(s,m,params): s.p.stdin.write(json.dumps({"jsonrpc":"2.0","method":m,"params":params})+"\n"); s.p.stdin.flush()
    def ask(s,m,params):
        s.n+=1; s.p.stdin.write(json.dumps({"jsonrpc":"2.0","id":s.n,"method":m,"params":params})+"\n"); s.p.stdin.flush()
        while True:
            l=s.p.stdout.readline()
            if not l: raise SystemExit("%s ended: %s"%(s.name,s.p.stderr.read()[-800:]))
            a=json.loads(l)
            if a.get("id")==s.n: return a
    def __call__(s,tool,**args):
        r=s.ask("tools/call",{"name":tool,"arguments":args}); r=r.get("result",r)
        text="\n".join(c.get("text","") for c in r.get("content",[])) if "content" in r else json.dumps(r)
        if r.get("isError") or "content" not in r: raise SystemExit("%s: %s %s: %s"%(s.name,tool,args,text[:600]))
        try: return json.loads(text)
        except ValueError: return text
    def close(s):
        s.p.stdin.close(); s.p.wait(60); e=s.p.stderr.read()
        if e.strip(): print("   stderr of",s.name,":",e.strip()[:300])
