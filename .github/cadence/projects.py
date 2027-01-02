"""Create the two isolated benchmark projects with the 0.2.17 shipping binary."""
import hashlib, json, os, shutil, subprocess as sp, sys
from pathlib import Path
here=Path(__file__).resolve().parent
def sha(f):
    return hashlib.sha256(f.read_bytes()).hexdigest()
def environment(folder):
    folder.mkdir(parents=True,exist_ok=True)
    env={k:v for k,v in os.environ.items() if not k.startswith('BAE_') and k not in ('RUST_LOG','RUST_BACKTRACE')}
    for k,item in [('HOME','profile'),('BAE_HOME','profile/BAE'),('TMPDIR','scratch')]:
        p=folder/item
        p.mkdir(parents=True,exist_ok=True)
        env[k]=str(p)+os.sep
    env.update(CFFIXED_USER_HOME=env['HOME'],BAE_AEX_PLUGIN_PATH='',BAE_AEX_ONLY_PLUGIN_PATH='1')
    return env
def tool(exe,path,body,place,create):
    requests=[
        ('initialize',{'protocolVersion':'2025-06-18','capabilities':{},'clientInfo':{'name':'preview-test','version':'1'}}),
        ('notifications/initialized',{}),
        ('tools/call',{'name':'sublayer_set_edit_target','arguments':{'id':'root'}}),
        ('tools/call',{'name':'script_run','arguments':{'source':body,'time_limit':30}})]
    def line(i,method,params):
        request=dict(jsonrpc='2.0',method=method,params=params)
        if i!=2: request['id']=i
        return json.dumps(request)+'\n'
    data=''.join(line(i,*row) for i,row in enumerate(requests,1))
    command=[exe,'mcp',path]+(['--create'] if create else [])+['--permission','any-layer']
    result=sp.run(command,cwd=place,env=environment(place),input=data,capture_output=True,encoding="utf-8",errors="replace",timeout=300)
    if result.returncode: raise RuntimeError(result.stderr[-350:])
    replies=[json.loads(line) for line in result.stdout.splitlines() if line.startswith('{')]
    last=next(reply for reply in replies if reply.get('id')==4)
    content=last.get('result',{}).get('structuredContent',{})
    if not content.get('ok'):
        raise RuntimeError(str(last)[:750])
    return content['output']['result']
