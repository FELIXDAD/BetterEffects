import os,subprocess as sp,sys,json
from pathlib import Path
src,dst=map(Path,sys.argv[1:])
import shutil
shutil.copyfile(src,Path(os.environ["GITHUB_WORKSPACE"])/"results"/"ofx.bae")
cmd=[os.environ['RELEASE'],'mcp','--name','editor','--permission','any-layer',str(src)]
js="app.project.items.addComp('Edit in 018',64,64,1,1,25);app.project.save(new File("+json.dumps(str(dst))+"));app.project.file.name"
messages=[('initialize',dict(protocolVersion='2025-06-18',capabilities={},clientInfo=dict(name='reader',version='1'))),('tools/call',dict(name='script_run',arguments=dict(source=js)))]
text=''.join(json.dumps(dict(jsonrpc='2.0',id=i,method=m,params=p))+'\n' for i,(m,p) in enumerate(messages,1))
done=sp.run(cmd,input=text,stdout=sp.PIPE,text=True,timeout=60,check=True)
print(done.stdout[:1800])
answer=json.loads(done.stdout.splitlines()[-1])['result']
assert answer['isError'] is False and answer['structuredContent']['output']['result']==dst.name
assert dst.is_file() and dst.stat().st_size>0

shutil.copyfile(dst,Path(os.environ["GITHUB_WORKSPACE"])/"results"/"ofx-018.bae")
