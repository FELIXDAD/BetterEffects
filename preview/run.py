"""Run two private Windows test builds against the same immutable projects."""
import ctypes as C
from ctypes import wintypes as W
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess as sp
import sys
import time
import zipfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import guard

OUT = HERE / 'measurements'
EXPECTED = {
    'Heavy': 'd39308fb23064fe7be6427eca838ae6c010dfc7a44a4d36e64c1f1c871591b17',
    'Plain': '6316ab9fe9349f858c75bd4812512468496c387e59bef2e6c631955ffb444842',
}
SIZES = {'Heavy': (3840, 2160, 360), 'Plain': (960, 540, 180)}
REVS = {'trace': '6e5a6363e61e4000718ff91874db1c298ec22d12', 'trial': '1ed4ad9420aa06c7208d7c9fdbabace2dbe68a14'}
clock = time.perf_counter

def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()

def write(file, data):
    with file.open('x', encoding='utf8') as f:
        json.dump(data, f, allow_nan=False, indent=2)

def require(condition, message):
    if not condition:
        raise RuntimeError(message)

def validate():
    require(HERE == Path.cwd().resolve() == guard.ROOT, 'Unexpected test directory')
    manifest = json.loads((HERE/'builds.json').read_bytes())
    for tag, revision in REVS.items():
        exe = HERE / tag / 'bae.exe'
        require(exe.resolve() == exe and manifest[tag]['commit'] == revision
                and digest(exe) == manifest[tag]['sha256'], 'Wrong build: '+tag)
    require(manifest['trace']['sha256'] != manifest['trial']['sha256'], 'Duplicate binaries')
    for case, sha in EXPECTED.items():
        file = HERE / 'inputs' / case / (case+'.bae')
        require(file.resolve() == file and digest(file) == sha, 'Wrong project: '+case)
    return manifest

def environment(home, mode):
    env = {k:v for k,v in os.environ.items() if not k.startswith(('BAE_','HEAVY_'))
           and k not in ('RUST_LOG','RUST_BACKTRACE','WGPU_BACKEND','WGPU_ADAPTER_NAME')}
    for key, path in [('HOME',home),('USERPROFILE',home),('APPDATA',home/'AppData'/'Roaming'),
                      ('LOCALAPPDATA',home/'AppData'/'Local'),('BAE_HOME',home/'BAE'),
                      ('TMPDIR',home/'tmp'),('TMP',home/'tmp'),('TEMP',home/'tmp')]:
        path.mkdir(parents=True,exist_ok=True)
        require(path.resolve() == path, 'Redirected environment path')
        env[key]=str(path)
    (home/'AppData'/'LocalLow').mkdir(exist_ok=True)
    env.update(BAE_AEX_PLUGIN_PATH='',BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_LOG='info,wgpu_core=warn,wgpu_hal=warn,naga=warn',
               BAE_MEASURE_PREVIEW='1')
    if mode=='pixels':
        env['HEAVY_DUMP']='1'
    elif mode=='profile':
        env['HEAVY_TRACE']='1'
    return env

class Memory(C.Structure):
    _fields_=[('size',W.DWORD),('faults',W.DWORD)]+[(s,C.c_size_t) for s in
        'peak_ws ws peak_paged paged peak_nonpaged nonpaged commit peak_commit private'.split()]

class Item(C.Structure):
    _fields_=[('name',W.LPWSTR),('status',W.DWORD),('value',C.c_int64)]

class ProcessCounters:
    def __init__(self, process):
        self.handle=W.HANDLE(int(process._handle))
        self.prefix=f'pid_{process.pid}_'
        self.psapi=C.WinDLL('psapi')
        self.pdh=C.WinDLL('pdh')
        self.query=W.HANDLE()
        self.counters={}
        self.peak={}
        if self.pdh.PdhOpenQueryW(None,0,C.byref(self.query))==0:
            for field in ('Dedicated','Shared'):
                c=W.HANDLE()
                counter=rf'\GPU Process Memory(*)\{field} Usage'
                if self.pdh.PdhAddEnglishCounterW(self.query,counter,0,C.byref(c))==0:
                    self.counters[field]=c

    def close(self):
        if self.query:
            self.pdh.PdhCloseQuery(self.query)

    def usage(self,c):
        size,count=W.DWORD(),W.DWORD()
        def array(buffer):
            return self.pdh.PdhGetFormattedCounterArrayW(c,0x400,C.byref(size),C.byref(count),buffer)
        array(None)
        if not 0<size.value<=1048576:
            return None
        buf=C.create_string_buffer(size.value)
        if array(buf) or count.value*C.sizeof(Item)>len(buf):
            return None
        rows=C.cast(buf,C.POINTER(Item))
        values=[rows[i].value for i in range(count.value) if rows[i].status in (0,1) and rows[i].name and rows[i].name.startswith(self.prefix)]
        return sum(values) if values else None

    def sample(self):
        m=Memory()
        m.size=C.sizeof(m)
        row={}
        if self.psapi.GetProcessMemoryInfo(self.handle,C.byref(m),m.size):
            row.update(peak_ws=m.peak_ws,peak_commit=m.peak_commit,private=m.private)
        if self.counters and not self.pdh.PdhCollectQueryData(self.query):
            for field,c in self.counters.items():
                v=self.usage(c)
                if v is not None:
                    row[field]=v
        for k,v in row.items():
            self.peak[k]=max(self.peak.get(k,0),v)
        return row

def run_sample(case, tag, mode, deadline):
    folder=OUT/f'{case}-{tag}-{mode}'
    folder.mkdir()
    project=folder/(case+'.bae')
    shutil.copyfile(HERE/'inputs'/case/project.name,project)
    require(digest(project)==EXPECTED[case], 'Project copy mismatch')
    env=environment(OUT/('profile-'+tag),mode)
    exe=HERE/tag/'bae.exe'
    with (folder/'stdout.log').open('xb') as out, (folder/'stderr.log').open('xb') as err, \
         (folder/'memory.jsonl').open('x') as memory:
        guard.require_hidden()
        require(guard.available_commit()>=33*guard.GIB, 'Low commit before launch')
        begin=clock()
        proc=sp.Popen([exe,'--headless','--smoke-test','1',project],cwd=folder,
                      stdin=sp.DEVNULL,stdout=out,stderr=err,env=env)
        monitor=None
        try:
            monitor=ProcessCounters(proc)
            while proc.poll() is None:
                if clock()>=min(deadline,begin+210) or (HERE/'STOP').exists():
                    raise TimeoutError('Time limit or stop requested')
                row=monitor.sample()
                print(json.dumps(dict(t=clock()-begin,**row)),file=memory,flush=True)
                try:
                    proc.wait(timeout=.12)
                except sp.TimeoutExpired:
                    pass
            monitor.sample()
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=2)
            if monitor:
                monitor.close()
                write(folder/'process.json',dict(start=begin,elapsed=clock()-begin,code=proc.returncode,peak=monitor.peak))
    logs=(folder/'stderr.log').read_text(encoding='utf8',errors='replace')
    markers=[s for s in logs.splitlines() if s.startswith(('HP ','HB ','HG ','preview-start '))]
    (folder/'timing.log').write_text('\n'.join(markers)+'\n',encoding='utf8')
    if re.search(r'device (was )?lost|DXGI_ERROR_DEVICE|GPU failed|GPU hang|device removed',logs,re.I):
        (OUT/'gpu.stop').touch()
        raise RuntimeError('GPU error')
    require(proc.returncode==0 and 'panicked at' not in logs and 'failed to render' not in logs,
            f'Application failed in {folder.name}, code {proc.returncode}')
    require(digest(project)==EXPECTED[case], 'Test project changed')
    record=json.loads((folder/'result.json').read_bytes())
    require('5090' in record['gpu'] and 'cap_mib=2048' in logs, 'Wrong GPU or missing cap')
    metrics=assess(record,case)
    metrics.update(case=case,tag=tag,mode=mode,peak=monitor.peak)
    write(folder/'metrics.json',metrics)
    print(json.dumps(metrics),flush=True)

def hashes(folder,case):
    w,h,n=SIZES[case]
    rows={}
    for line in (folder/'pixels.tsv').read_text().splitlines():
        i,x,y,d=line.split()
        i=int(i)
        require((int(x),int(y))==(w,h) and re.fullmatch('[a-f0-9]{64}',d), 'Invalid frame')
        require(rows.setdefault(i,d)==d, 'Inconsistent duplicate frame')
    require(set(rows)==set(range(n)), 'Incomplete frame range: '+str(sorted(set(range(n))-set(rows))[:10]))
    return rows

def worker():
    guard.require_hidden()
    deadline=float(os.environ['PERF_CLOCK_END'])
    write(OUT/'builds.json',validate())
    warnings=[]
    for mode,order in [('pixels',['trace','trial']),('profile',['trial','trace']),('play',['trace','trial'])]:
        for case in ('Heavy','Plain'):
            for tag in order:
                require(clock()+15<deadline and not (HERE/'STOP').exists(), 'End of slot')
                run_sample(case,tag,mode,deadline)
            if mode=='pixels':
                try:
                    a,b=[hashes(OUT/f'{case}-{tag}-pixels',case) for tag in order]
                    different=[n for n in a if a[n]!=b[n]]
                    write(OUT/(case+'-comparison.json'),dict(count=len(a),different=different))
                    if different:
                        warnings.append(case+' differs at '+str(different[:10]))
                except (OSError,ValueError,RuntimeError) as e:
                    warnings.append(case+' '+str(e))
                write(OUT/(case+'-audit.json'),warnings)
    print('Checks:', warnings or 'all frame digests match',flush=True)
    return 2 if warnings else 0

def pack():
    target=HERE/'results.zip'
    with zipfile.ZipFile(target,'x',zipfile.ZIP_DEFLATED) as z:
        for pattern in ['*.json','guard-*/guard.json','guard-*/adapter.tsv','guard-*/worker.log','*/process.json',
                        '*/memory.jsonl','*/metrics.json','*/timing.log','*/pixels.tsv','*/result.json']:
            for f in OUT.glob(pattern):
                if f.resolve()==f and f.is_file() and f.stat().st_size<=20*1024**2:
                    z.write(f,f.relative_to(OUT).as_posix())
    with zipfile.ZipFile(target) as z:
        require(z.namelist() and z.testzip() is None,'Invalid results archive')
    print(target.name,target.stat().st_size,digest(target),flush=True)


def assess(data,case):
    w,h,hz,n={'Plain':(960,540,30,180),'Heavy':(3840,2160,60,360)}[case]
    assert data['kind']=='preview-v1' and data['comp']==case
    assert data['expected']==n and data['rate']==hz and data['size']==[w,h] and data['ui']==[1920,1080]
    assert data['columns']==['frame','draw_ms','submit_ms','complete_ms','gap_ms']
    assert 0<=data['cached_before']<=n and data['first_ms']>0 and data['redraws']>=n
    assert data['first_texture']==[w,h] and data['source_textures']==[[w,h]]
    assert len(data['frames'])==n
    gaps,whole=[],[]
    last=0
    for i,(serial,drawn,sent,done,gap) in enumerate(data['frames'],1):
        assert serial==i and 0<=drawn<=sent<=done and done>=last
        assert abs(done-last-gap)<.00001
        gaps.append(gap)
        whole.append(done-drawn)
        last=done
    assert math.isfinite(last) and last>0
    p95=lambda v:sorted(v)[math.ceil(len(v)*.95)-1]
    med=statistics.median
    return dict(first_ms=data['first_ms'],cached=data['cached_before'],fps=1000*n/last,
                six_seconds_ms=last,first_play_ms=gaps[0],last_half_gap_ms=med(gaps[n//2:]),
                first_half_gap_ms=med(gaps[:n//2]),gap_p95_ms=p95(gaps),longest_ms=max(gaps),
                frame_median_ms=med(whole),frame_p95_ms=p95(whole),redraws=data['redraws'])


def main():
    if os.name!='nt' or sys.version_info<(3,10) or not sys.flags.isolated or not __debug__:
        raise SystemExit('Use Windows Python 3.10+ with -I -B')
    if sys.argv[1:]==['--check']:
        print(validate())
        return 0
    if sys.argv[1:]:
        raise SystemExit('No extra arguments')
    if os.environ.get('PERF_HIDDEN_NAME'):
        return worker()
    require(not OUT.exists() and not (HERE/'results.zip').exists(), 'Retain the first results')
    validate()
    try:
        return guard.supervise(Path(__file__),clock())
    finally:
        if OUT.is_dir():
            pack()

if __name__=='__main__':
    raise SystemExit(main())
