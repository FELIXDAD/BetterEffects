from pathlib import Path
import struct,zlib,sys,json,subprocess as sp,os,math
base=Path.cwd()
exe,=list((base/'dist').rglob('bae.exe'))
def png(path):
    data=path.read_bytes()
    assert data[:8]==b'\x89PNG\r\n\x1a\n'
    w,h,bits,kind,_,_,interlace=struct.unpack_from('>2I5B',data,16)
    assert (w,h,bits,interlace)==(640,360,8,0) and kind in (2,6)
    bpp=3 if kind==2 else 4
    pos=8; raw=b''
    while pos<len(data):
        n,tag=struct.unpack_from('>I4s',data,pos)
        if tag==b'IDAT': raw+=data[pos+8:pos+8+n]
        pos+=12+n
    raw=zlib.decompress(raw)
    size=w*bpp
    prev=bytearray(size)
    out=bytearray()
    for y in range(h):
        pos=y*(size+1); ft=raw[pos]
        row=bytearray(raw[pos+1:pos+1+size])
        assert ft<=4
        if ft:
            for x in range(size):
                a=row[x-bpp] if x>=bpp else 0
                b=prev[x]
                c=prev[x-bpp] if x>=bpp else 0
                if ft==4:
                    p=a+b-c
                    pa,pb,pc=abs(p-a),abs(p-b),abs(p-c)
                    f=a if pa<=pb and pa<=pc else b if pb<=pc else c
                else: f=a if ft==1 else b if ft==2 else (a+b)//2
                row[x]=(row[x]+f)&255
        prev=row
        if bpp==4:
            assert min(row[3::4])==255
            row=row.copy()
            del row[3::4]
        out.extend(row)
    return out
ref=png(base/'source.png')
def run(name,src):
    project=base/(name+'.bae')
    js="app.newProject();var m=app.project.importFile(new ImportOptions(new File('%s')));var c=app.project.items.addComp('Main',640,360,1,2,24);c.layers.add(m);app.project.save(new File('%s'));'MADE '+c.numLayers"%(src.as_posix(),project.as_posix())
    queries=[('initialize',{'protocolVersion':'2025-03-26','capabilities':{},'clientInfo':{'name':'decode','version':'1'}}),('notifications/initialized',{}),('tools/call',{'name':'script_run','arguments':{'source':js}})]
    inp=b''.join((json.dumps(dict({'jsonrpc':'2.0','method':m,'params':a},**({'id':i} if i!=2 else {})))+'\n').encode() for i,(m,a) in enumerate(queries,1))
    p=sp.run([exe,'mcp'],input=inp,capture_output=True,creationflags=sp.CREATE_NO_WINDOW,timeout=22)
    print(name,'project',p.returncode,project.exists(),flush=True)
    if p.returncode or not project.exists():
        print(p.stdout.decode('utf-8','replace')[-600:],p.stderr.decode('utf-8','replace')[-400:])
        return False
    dest=base/(name+'.png')
    p=sp.run([exe,'render',project,'--comp','Main','--frame','24','--threads','1','--bits','8','--json','-o',dest],capture_output=True,creationflags=sp.CREATE_NO_WINDOW,timeout=25)
    print(name,'render',p.returncode,flush=True)
    if p.returncode:
        print(p.stdout.decode('utf-8','replace')[-1000:],p.stderr.decode('utf-8','replace')[-400:])
        return False
    r=json.loads(p.stdout)
    print(name,'gpu',r['gpu'],'warnings',r['warnings'],'failed_footage',r['failed_footage'],'frames',r['frames'],flush=True)
    assert not r['failed_footage'] and not r['failed_effects'] and len(r['frames'])==1 and r['frames'][0]['frame']==24
    rgb=png(Path(r['frames'][0]['file']))
    errors=[abs(a-b) for a,b in zip(rgb,ref)]
    n=len(errors); mean=sum(errors)/n
    rmse=math.sqrt(sum(v*v for v in errors)/n)
    print(name,'channels',n,'MAE',round(mean,4),'max',max(errors),'RMSE',round(rmse,4),'PSNR',round(20*math.log10(255/rmse),3) if rmse else 'inf','over_3_pct',round(100*sum(v>3 for v in errors)/n,4),flush=True)
    return True
ci=os.environ.get('GITHUB_ACTIONS')=='true'
if ci: assert run('control',base/'source.png')
ok=[run('hevc'+s,base/('clip'+s+'.mp4')) for s in ('8','10')]
print('decoded',ok,flush=True)
if not ci and not all(ok): sys.exit(2)
