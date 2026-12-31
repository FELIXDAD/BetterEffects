from pathlib import Path
import json, os, sys, subprocess, hashlib
exe = str(Path(sys.argv[1]).resolve())
base = Path(sys.argv[2]).resolve()
base.mkdir(parents=True,exist_ok=True)
home = base/'home'
home.mkdir(exist_ok=True)
env = dict(os.environ, HOME=str(home), BAE_HOME=str(home/'profile'), BAE_AEX_ONLY_PLUGIN_PATH='1', BAE_LANG='zh-CN', PYTHONUTF8='1')
def run(*args,stdin=''):
    return subprocess.run([exe,*map(str,args)], cwd=base, env=env, input=stdin, capture_output=True, encoding='utf-8',errors='replace',timeout=120)
def call(project,name,args):
    calls=[('initialize',dict(protocolVersion='2025-03-26',capabilities={},clientInfo=dict(name='shape-check',version='1'))),('tools/call',dict(name=name,arguments=args))]
    msg=''.join(json.dumps(dict(jsonrpc='2.0',id=i,method=m,params=p))+'\n' for i,(m,p) in enumerate(calls,1))
    r=run('mcp','--permission','any-layer','--create',project,stdin=msg)
    assert r.returncode==0,r.stderr[-600:]
    a=json.loads(r.stdout.splitlines()[-1])
    assert not a.get('error') and not a['result'].get('isError'),str(a)[-600:]
    out=a['result']['structuredContent']
    assert not out.get('output',{}).get('error'),str(out)[-600:]
def add(tag):return "g.addProperty('ADBE Vector "+tag+"');"
init="""var c=app.project.items.addComp('Scene',320,180,1,2,25);
var l=c.layers.addShape(), root=l.property('ADBE Root Vectors Group');
var g=root.addProperty('ADBE Vector Group').property('ADBE Vectors Group');"""
rect=add('Shape - Rect')
path=lambda points: "var s=new Shape();s.vertices="+points+";s.closed=false;g.addProperty('ADBE Vector Shape - Group').property('ADBE Vector Shape').setValue(s);"
cases={'rectangle':rect,'ellipse':add('Shape - Ellipse'),'polygon':"g.addProperty('ADBE Vector Shape - Star').property('ADBE Vector Star Type').setValue(2);",
'path':path('[[0,0],[24,0],[8,16]]'),'onepoint':path('[[1,2]]'),
'dash':rect+"var d=g.addProperty('ADBE Vector Graphic - Stroke').property('ADBE Vector Stroke Dashes');d.addProperty('ADBE Vector Stroke Dash 1').setValue(15);",
'empty':'','nested':"g=g.addProperty('ADBE Vector Group').property('ADBE Vectors Group');"+rect,
'expression':"g.addProperty('ADBE Vector Shape - Rect').property('ADBE Vector Rect Size').expression='[80+time,30]';",
'keys':"var size=g.addProperty('ADBE Vector Shape - Rect').property('ADBE Vector Rect Size');size.setValueAtTime(0,[50,50]);size.setValueAtTime(1,[80,60]);",
'many':"for(var i=0;i<300;i++){root.addProperty('ADBE Vector Group').property('ADBE Vectors Group').addProperty('ADBE Vector Shape - Rect');}",
'standard14':"for(var i=0;i<12;i++){var a=g.addProperty('ADBE Vector Shape - Ellipse');a.name='Dot'+i;a.property('ADBE Vector Ellipse Size').setValue([8,8]);a.property('ADBE Vector Ellipse Position').setValue([i*12-66,0]);}"+add("Graphic - Fill")}
for k in ['Fill','Stroke','G-Fill','G-Stroke']:cases[k]=rect+add('Graphic - '+k)
for k in ['Trim','Repeater','Wiggler','Roughen','Merge','RC','Offset','PB','Twist','Zigzag']:cases[k]=rect+add('Filter - '+k)
def low(n):
    commands=[]
    def op(command,**params):commands.append(dict(command=command,params=params))
    def create(p,t):op('prim_create',path=p,prim_type=t)
    def val(p,a,t,v):op('attr_set',path=p,attr=a,value=dict(type=t,value=v))
    op('comp_create',name='Scene',width=320,height=180,fps=25,duration='50f')
    op('layer_create',comp='/comps/Scene',name='Ink',kind='shape')
    r='/comps/Scene/layers/Ink/contents'
    create(r,'ShapeGroup' if n in (1,4) else 'Folder')
    g=r+'/Spots'
    create(g,'ShapeGroup')
    if n==3:
        g+='/Inner'
        create(g,'ShapeGroup')
    if n==5:
        g+='/contents'
        create(g,'Folder')
    for i in range(12):
        if i==4 and n==4:
            create(g+'/contents','Folder')
        p=g+('/contents' if n==4 and 4<=i<8 else '')+'/Dot'+str(i)
        create(p,'Rect' if n==2 else 'Ellipse')
        val(p,'size','vec2',[8,8])
        val(p,'position','vec2',[12*i-66,0])
    create(g+'/Paint','Fill')
    val(g+'/Paint','color','color',[0.1,0.6,0.9,1])
    return dict(label='Shape groups',commands=commands)
def sha(f):return hashlib.sha256(f.read_bytes()).hexdigest()
if __name__=='__main__':
    errors=[]
    for k in (sys.argv[3:] or [*cases,*['low'+str(i) for i in range(1,6)]]):
        try:
            src=base/(k+'.bae'); dst=base/(k+'.aep')
            if k.startswith('low'):call(src,'command_batch',low(int(k[-1])))
            else:call(src,'script_run',dict(source=init+cases[k]+'g.numProperties;'))
            before={p:sha(p) for p in [src,*src.rglob('*')] if p.is_file()}
            r=run('export-aep',src,'--out',dst)
            assert before=={p:sha(p) for p in [src,*src.rglob('*')] if p.is_file()}
            print(k,r.returncode,dst.stat().st_size if dst.exists() else 0,r.stderr[-330:],flush=True)
            if r.returncode:errors.append(k)
        except Exception as e:
            print(k,'SETUP',e,flush=True)
            errors.append(k)
    if 'rectangle' in cases and (base/'rectangle.aep').exists():
        old=base/'rectangle.aep'
        initial=sha(old)
        for dest in [old,base/"空 白 #&'() %.aep"]:
            r=run('export-aep',old,'-o',dest)
            print('same' if dest==old else 'special',r.returncode,r.stderr[-275:],dest.exists(),sha(old)==initial)
        if os.name!='nt':
            d=base/'read_only'
            d.mkdir(exist_ok=True); d.chmod(0o555)
            try:
                r=run('export-aep',old,'-o',d/'check.aep')
                print('readonly',r.returncode,r.stderr[-275:],(d/'check.aep').exists(),sha(old)==initial)
            finally:d.chmod(0o755)
    print('failures',errors)
