from pathlib import Path
import os,json,sys
from desk import execute
root=Path.cwd()
(root/'evidence').mkdir()
(root/'empty').mkdir()
os.environ.update(NO_PROXY='localhost,127.0.0.1',no_proxy='localhost,127.0.0.1',BAE_GPU_VALIDATION='0',BAE_HOME=str(root/'isolated'),
   BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(root/'empty'),BAE_LANG="en",PYTHONUTF8='1')
for mode in ['about', 'sync', 'frames']:
    log=root/(mode+'.txt')
    code="import runpy;runpy.run_path("+repr(mode+'.py')+",run_name='__main__')"
    try:
        rc=execute(code,root,log,270,lambda _:None)
        print(mode,'exit',rc)
    finally:
        if log.exists():print(log.read_text('utf-8','replace')[-1800:])
assert all((root/(mode+'.txt')).is_file() and 'Traceback' not in (root/(mode+'.txt')).read_text('utf-8','replace') for mode in ['about', 'sync', 'frames'])
