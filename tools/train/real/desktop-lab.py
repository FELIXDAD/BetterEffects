from pathlib import Path
import os,json,subprocess as sp,hashlib
from desk016 import execute
root=Path.cwd()
assert os.environ.get('GITHUB_ACTIONS')=='true' and root.name=='rehearsal'
(root/'trial-016.marker').write_text('CI')
(root/'user').mkdir()
os.environ.update(BAE_HOME=str(root/'user'),NO_PROXY='127.0.0.1,localhost',BAE_GPU_VALIDATION='0')
v=json.loads((root/'releases.json').read_text())['0.2.15']
name='BAE-0.2.15-x86_64-windows.zip'
sp.run(['curl.exe','--retry','2','--max-time','120','-fsSL','-o',name,'https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.15/'+name],check=True)
assert hashlib.sha256(Path(name).read_bytes()).hexdigest()==v['files'][name]
os.environ['BAE_BUILD_SHA']=v['commit']
job="""from compare import *
from overlap import pair
v=json.loads((root/'releases.json').read_text())['0.2.15']
install(15,v['commit'],v['files']['BAE-0.2.15-x86_64-windows.zip'])
pair(15,'built-in','ADBE Gaussian Blur 2',newdir('empty'))
"""
log=root/'lab.txt'
try:
    code=execute(job,root,log,400,lambda job:None)
    assert code==0,code
finally:
    if log.exists():print(log.read_text('utf8','replace')[-1450:])
