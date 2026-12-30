"""Run only within a supervised, headless Windows job. See README."""
from pathlib import Path
import sys,os,subprocess as sp,json
sys.dont_write_bytecode=True
import bench
base=Path(__file__).resolve().parent
exe=Path(sys.argv[1]).resolve(strict=True)
root=Path(sys.argv[2]).absolute()
match=sys.argv[3]
demo=match=='ADBE Echo'
if not demo and match!='S_TimeSlice':raise RuntimeError('unexpected effect')
if not demo:
    plugin=Path(sys.argv[4]).resolve(strict=True)
    if plugin.drive.upper() not in ('C:','D:','E:') or plugin.suffix.lower()!='.aex':raise RuntimeError('local aex only')
    if list(plugin.parent.rglob('*.aex'))!=[plugin]:raise RuntimeError('other plug-ins in same folder, stop for review')
root.mkdir(exist_ok=False)
for child in ('home','out','empty'):(root/child).mkdir()
env=dict(os.environ,HOME=str(root),BAE_HOME=str(root/'home'),TEMP=str(root),TMP=str(root),
    BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(root/'empty' if demo else plugin.parent),BAE_AEX_TIMING='1',
    BAE_AEX_TRACE='1',BAE_AEX_RUNNERS='1',BAE_AEX_MEMORY='3500',PYTHONUTF8='1',PYTHONDONTWRITEBYTECODE='1')
os.chdir(root)
p=dict(name='perf',w=1920,h=1080,bpc=8,fps=30,frames=900,match=match,footage=(base/'h264.mp4').as_posix(),sequence=False)
if demo:p['values']=[{'match':'ADBE Echo-0002','value':6}]
source='var PERF='+json.dumps(p)+';\n'+(base/'build_comp.jsx').read_text(encoding='utf-8')
project=str(root/'probe.bae')
bench.mcp_script(str(exe),project,source,env)
with (root/'timing.log').open('xb') as log:
    r=sp.run([exe,'render',project,'--comp','perf','--frames','414-419','--threads','1','-o',root/'out/f_####.tif',
            '--format','tiff','--depth','8','--json','--log','info,bae_aex::timing=debug,bae_media::frames=trace'],env=env,stderr=log,stdout=sp.PIPE,timeout=100)
(root/'report.json').write_bytes(r.stdout)
r.check_returncode()
d=json.loads(r.stdout)
assert not d['failed_effects'] and not d['failed_footage'] and len(d['frames'])==6
assert len([f for f in (root/'out').glob('*.tif') if f.stat().st_size>0])==6
print('render ms',[round(q['render_ms'],2) for q in d['frames']])
print('decoded',sum('made: movie' in s for s in (root/'timing.log').read_text(encoding='utf-8',errors='replace').splitlines()))
