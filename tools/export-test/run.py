"""Private desktop and menu invocation adapted from train 394realc."""
import os,subprocess as sp,zipfile
from pathlib import Path
from desk016 import execute
root=Path.cwd()
assert os.environ.get('GITHUB_ACTIONS')=='true' and root.name=='rehearsal'
(root/'trial-016.marker').write_text('CI')
(root/'user').mkdir()
os.environ.update(BAE_HOME=str(root/'user'),NO_PROXY='127.0.0.1,localhost',BAE_GPU_VALIDATION='0')
for v,sha in [(14,b'6293902b54164057d024ef7569bd9843b9d41b78'),(15,b'476c34c25f81a618b5366fd034d227c3fc5a1646')]:
    name=f'BAE-0.2.{v}-x86_64-windows.zip'
    sp.run(['curl.exe','--retry','2','--max-time','120','-fsSL','-o',name,f'https://github.com/FELIXDAD/BetterEffects/releases/download/v0.2.{v}/'+name],check=True)
    d=root/f'app-{v}'
    d.mkdir()
    with zipfile.ZipFile(name) as z:
        assert all((d/p).resolve().is_relative_to(d) and ':' not in p for p in z.namelist())
        assert z.testzip() is None
        z.extractall(d)
    f=d/'bae.exe'
    assert f.is_file() and sha in f.read_bytes() and (d/'bae-aex-runner.exe').is_file()
    print(v,sha,f.stat().st_size)
log=root/'lab.txt'
try:
    code=execute('import check; check.test()',root,log,1150,lambda job:None)
    assert code==0,code
finally:
    if log.exists(): print(log.read_text('utf8','replace')[-1900:])
