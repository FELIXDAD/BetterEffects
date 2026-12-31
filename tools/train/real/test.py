"""Rehearse only with public signed releases and a built-in effect, on disposable CI."""
import subprocess as sp,sys,time,json,zipfile,hashlib,os,traceback
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS')=='true'
w=Path.cwd()
assert w==w.resolve()
(w/'trial-016.marker').write_text('CI')
h=w/'user';h.mkdir()
os.environ.update(BAE_HOME=str(h),NO_PROXY='127.0.0.1,localhost',BAE_GPU_VALIDATION='0')
from compare import install, scenes,styles,smoke_pair,record,newdir,exe
from overlap import pair
errors=[]
def check(key,fn):
    try:
        fn();print('OK',key,flush=True)
    except Exception as exc:
        traceback.print_exc()
        errors.append(key)
        print('FAIL',key,str(exc)[:155],flush=True)
versions=json.loads((w/'releases.json').read_text())
for i in [14,15]:
    v='0.2.'+str(i)
    for name in versions[v]['files']:
        path=w/name
        sp.run(['curl.exe','--retry','2','--max-time','120','-fsSL','-o',str(path),'https://github.com/FELIXDAD/BetterEffects/releases/download/v'+v+'/'+name],check=True)
        assert hashlib.sha256(path.read_bytes()).hexdigest()==versions[v]['files'][name]
    install(i,versions[v]['commit'],versions[v]['files'][f'BAE-{v}-x86_64-windows.zip'])
os.environ['BAE_BUILD_SHA']=versions['0.2.15']['commit']
def update():
    from upd14 import inventory,walk,serve
    serve()
    expected=inventory(exe(15).parent)
    for how in ['full','delta']:
        result=walk(w/'update-14.exe',w/'BAE-0.2.15-x86_64-windows.zip',expected,how,'0.2.14')
        record(newdir('update-result-'+how),result)
check('overlap',lambda:pair(15,'built-in','ADBE Gaussian Blur 2',newdir('empty')))
check('update',update)
check('scenes',lambda:scenes(14,15))
check('styles',lambda:styles(14,15))
check('4K',lambda:smoke_pair(14,15))
assert not errors,errors
