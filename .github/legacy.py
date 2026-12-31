from pathlib import Path
import json,sys,subprocess,os,traceback
from PIL import Image,ImageChops
tmp=Path(os.environ['RUNNER_TEMP'])
out=Path('output')
version=sys.argv[1]
exe=tmp/version
source=tmp/'numbers.aep'
log=(out/(version+'.txt')).open('w')
values={1:('int',2),2:('bool',False),3:('float',1234.5),4:('int',2),5:('bool',False),6:('vec2',[100.,65.]),7:('int',4),8:('color',[.25,1.,.5,1.]),9:('color',[0.,.5,1.,1.]),10:('float',3.),11:('float',55.),12:('float',7.),13:('bool',True),14:('bool',False)}
def create(name,ids,path):
    args=[exe,'mcp','--name','tester','--permission','any-layer',path,'--create']
    if name=='aep':args+=['--from',source]
    p=subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,text=True)
    i=0
    def rpc(method,params):
        nonlocal i
        i+=1
        print(json.dumps(dict(jsonrpc="2.0",method=method,params=params,id=i)),file=p.stdin,flush=True)
        line=p.stdout.readline()
        assert line,(name,method,params)
        reply=json.loads(line)
        assert not reply.get('error') and not reply['result'].get('isError'),(method,params,reply)
        return reply['result']
    def cmd(tool,**args):
        return rpc('tools/call',dict(name=tool,arguments=args))['structuredContent'].get('output')
    try:
        rpc('initialize',dict(protocolVersion='2025-06-18',capabilities={},clientInfo=dict(name='tester',version='1')))
        if name!='aep':
            comp=cmd('comp_create',name='Num',width=640,height=360,fps=25)['path']
            layer=cmd('layer_create',comp=comp,kind='solid',color=[0.,0.,.25,1.],size=[640,360])['path']
            fx=cmd('effect_apply',layers=[layer],match_name='ADBE Numbers2')['effects'][0]
            for k in ids:
                t,v=values[k]
                cmd('attr_set',path=fx,attr='param:%04d'%k,value=dict(type=t,value=v))
            if name=='keys':
                for time,size in [(0,48.),(1,63.)]:
                    cmd('key_set',path=fx,attr='param:0011',time=time,keyframe=dict(value=dict(type='float',value=size)))
    finally:
        p.stdin.close()
        assert p.wait(timeout=60)==0
    assert path.exists()
def render(name,path,frame=0):
    comp='Numbers90' if name in ('aep','direct') else 'Num'
    base=version+'-'+name+'-'+str(frame)
    subprocess.run([exe,'render',path,'--comp',comp,'--frame',str(frame),'-o',out/(base+'_####.png')],check=True,stdout=log,stderr=log,timeout=100)
    pic=next(out.glob(base+'_*.png'))
    im=Image.open(pic).convert('RGBA')
    assert im.size==(640,360)
    print(pic,im.getbbox(),len(set(im.getdata())))
    return im
def compare(name,a,b):
    diff=ImageChops.difference(a,b)
    count=sum(v!=(0,0,0,0) for v in diff.getdata())
    print('diff',name,count,diff.getextrema())
    return count
def report(obj):
    if isinstance(obj,dict):
        attrs={k:v for k,v in obj.items() if k.startswith('param:')}
        if attrs:print('params',json.dumps(attrs,sort_keys=True))
        for v in obj.values():report(v)
    elif isinstance(obj,list):
        for v in obj:report(v)
failed=False
for name,ids in [('size',[11]),('track',[12]),('display',[7]),('spacing',[13]),('stroke',[10]),('defaults',[]),('all',values),('keys',[]),('aep',[])]:
    path=tmp/(name+'.bae')
    print(name,version)
    try:
        if version=='old':create(name,ids,path)
        data=subprocess.check_output([exe,'export-json',path],stderr=log,timeout=60)
        report(json.loads(data))
        for frame in ([0,1] if name=='keys' else [0]):
            pic=render(name,path,frame)
            if version=='new':
                prev=Image.open(next(out.glob('old-'+name+'-'+str(frame)+'_*.png'))).convert('RGBA')
                diff=compare(name,prev,pic)
                if name=='aep':
                    compare('new-vs-direct',pic,render('direct',source))
                elif diff:failed=True
    except Exception:
        failed=True
        traceback.print_exc()
sys.exit(int(failed))
