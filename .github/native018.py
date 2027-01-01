"""Time the packaged app through the OS launcher, its first present and a UI-thread reply."""
import ctypes
import http.client
import json
import os
from pathlib import Path
import re
import signal
import subprocess as sp
import sys
import time

mac=sys.platform=='darwin'
clock=time.perf_counter

def own_pid(endpoint, process, exe):
    pid=endpoint['pid']
    if not isinstance(pid,int) or pid<=1:
        raise RuntimeError('No valid app PID')
    if mac:
        library=ctypes.CDLL('/usr/lib/libproc.dylib')
        b=ctypes.create_string_buffer(4096)
        if library.proc_pidpath(pid,b,len(b))<=0 or not Path(os.fsdecode(b.value)).samefile(exe):
            raise RuntimeError('Endpoint does not belong to this build')
    elif pid!=process.pid:
        raise RuntimeError('Another process owns this endpoint')
    return pid

class Channel:
    def __init__(self,endpoint,deadline):
        m=re.fullmatch(r'http://127\.0\.0\.1:(\d+)/mcp',endpoint['url'])
        if not m:
            raise RuntimeError('Expected the app on loopback')
        self.port=int(m.group(1))
        self.deadline=deadline
        self.headers={'Content-Type':'application/json','Authorization':'Bearer '+endpoint['token'],
                      'Accept':'application/json, text/event-stream'}
        self.n=0

    def request(self,method,params):
        self.n+=1
        data={'jsonrpc':'2.0','method':method,'params':params}
        if not method.startswith('notifications/'):
            data['id']=self.n
        left=self.deadline-clock()
        if left<=0:
            raise TimeoutError('No time left for the UI thread')
        h=http.client.HTTPConnection('127.0.0.1',self.port,timeout=min(8,left))
        try:
            h.request('POST','/mcp',json.dumps(data),self.headers)
            r=h.getresponse()
            body=r.read()
            if r.status//100!=2:
                raise RuntimeError('App returned HTTP '+str(r.status))
            if r.getheader('Mcp-Session-Id'):
                self.headers['Mcp-Session-Id']=r.getheader('Mcp-Session-Id')
            if 'id' not in data:
                return
            m=json.loads(body)
            if m.get('id')!=self.n or m.get('error') or m['result'].get('isError'):
                raise RuntimeError('UI request did not succeed')
            return m['result']
        finally:
            h.close()

    def initialize(self):
        self.request('initialize',{'protocolVersion':'2025-03-26','capabilities':{},
                                   'clientInfo':{'name':'bae-release-check','version':'1'}})
        self.request('notifications/initialized',{})

    def script(self,source):
        answer=self.request('tools/call',{'name':'script_run','arguments':{'source':source}})
        info=answer.get('structuredContent')
        if not isinstance(info,dict):
            text=''.join(v.get('text','') for v in answer.get('content',[]))
            info=json.loads(text)
        if info.get('ok')!=True:
            raise RuntimeError('Script did not receive a successful result')
        return info

def read_after(path,position):
    try:
        with path.open('rb') as f:
            f.seek(position)
            return f.read()
    except (PermissionError,FileNotFoundError):
        return b''

def desktop(exe,env,folder,deadline,project=None,play=False):
    """The first successful frame is emitted from the presented branch after frame.present."""
    home=Path(env['BAE_HOME'])
    endpoint=home/'state/mcp-endpoint.json'
    if endpoint.exists():
        raise RuntimeError('Refusing to reuse an active session')
    err=folder/'native.log'
    out=folder/'native.out'
    err.touch(exist_ok=False)
    out.touch(exist_ok=False)
    if project and not Path(project).exists():
        raise RuntimeError('No project')
    args=[str(project)] if project else []
    env=dict(env,BAE_LOG='warn,bae_frame=debug')
    if play:
        env.update(BAE_PLAY_REPORT='5',BAE_PLAY_COMP='Plain',BAE_LOG='info,bae_frame=debug')
    cmd=[str(exe),"--log","info,bae_frame=debug,wgpu_core=warn,wgpu_hal=warn,naga=warn,winit=warn"]+args
    channel=None
    own=None
    first=None
    raw=b''
    fallback=b''
    session_path=None
    seen_logs=set((home/'logs').glob('bae-*.log'))
    cutoff=min(deadline,clock()+18)
    with out.open('ab') as stdout, err.open('ab') as stderr:
        begin=clock()
        proc=sp.Popen(cmd,stdout=stdout,
                      stderr=stderr,cwd=folder,env=env)
        try:
            while clock()<cutoff:
                if first is None:
                    raw+=read_after(err,len(raw))
                    if not raw and session_path is None:
                        session_path=next((x for x in (home/'logs').glob('bae-*.log') if x not in seen_logs),None)
                    if session_path is not None:
                        fallback+=read_after(session_path,len(fallback))
                    if re.search(rb'bae_frame[^\n]*\bms=',raw) or re.search(rb'bae_frame[^\n]*\bms=',fallback):
                        first=clock()
                if proc.poll() is not None:
                    raise RuntimeError('Window closed before probe')
                if first is not None:
                    try:
                        data=json.loads(endpoint.read_bytes())
                    except (FileNotFoundError,PermissionError,ValueError):
                        data=None
                    if data:
                        own=own_pid(data,proc,exe)
                        channel=Channel(data,cutoff)
                        break
                time.sleep(.002)
            if channel is None:
                raise TimeoutError('No first presented frame or isolated endpoint')
            channel.initialize()
            issued=clock()
            channel.script('app.project.numItems;')
            ready=clock()
            result={'first_ms':(first-begin)*1000,'usable_ms':(ready-begin)*1000,
                    'reply_ms':(ready-issued)*1000}
            if play:
                proc.wait(timeout=max(.01,cutoff-clock()))
                text=out.read_text(encoding='utf8',errors='replace')+'\n'+err.read_text(encoding='utf8',errors='replace')
                if 'play report:' not in text:
                    for current in set((home/'logs').glob('bae-*.log'))-seen_logs:
                        text+=current.read_text(encoding='utf8',errors='replace')
                match=re.search(r'play report: ([\d.]+) pictures/s for ([\d.]+) s of a ([\d.]+) fps comp, speed ([\d.]+); first after ([\d.]+) ms, longest gap ([\d.]+) ms, ([\d.]+) ms',text)
                if not match or float(match[1])<=0 or float(match[2])<4.8:
                    raise RuntimeError('No complete playback in the app')
                result.update(dict(zip(('fps','duration_s','source_fps','speed','play_first_ms','gap_ms','steady_gap_ms'),map(float,match.groups()))))
            return result
        finally:
            if proc.poll() is None and channel:
                try:
                    channel.script('app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1')
                except Exception:
                    pass
            if proc.poll() is None:
                try:
                    proc.wait(timeout=min(7,max(.1,deadline-clock())))
                except sp.TimeoutExpired:
                    if mac:
                        if own is None and endpoint.exists():
                            own=own_pid(json.loads(endpoint.read_bytes()),proc,exe)
                        if own and endpoint.exists() and own_pid(json.loads(endpoint.read_bytes()),proc,exe)==own:
                            os.kill(own,signal.SIGTERM)
                        else:
                            proc.terminate()
                    else:
                        proc.terminate()
                    proc.wait(timeout=4)
                    raise RuntimeError('Test window needed a forced close')
            if proc.returncode:
                raise RuntimeError('App exited with status '+str(proc.returncode))

