"""The app alone runs the playback event loop. There is no polling or pacing here."""
import os, sys, shutil, subprocess as sp, json, hashlib
from pathlib import Path
root=Path(__file__).resolve().parent
sys.path.insert(0,str(root))
from read import read
from projects import tool,environment
out=root/'readings'
out.mkdir(exist_ok=True)
suffix='.exe' if os.name=='nt' else ''
executables={name:root/name/('bae'+suffix) for name in ['base','next']}
scene=(root/'plain.jsx').read_text(encoding="utf-8")
fixtures={}
for fps in (30,60):
    directory=root/f'setup-{fps}'
    directory.mkdir()
    target=directory/f'Plain{fps}.bae'
    source=scene.replace('1,6,30);',f'1,6,{fps});')
    code=tool(executables['base'],target,source,directory,True)
    assert code=='Plain' and target.is_file(),str(code)
    print(fps,hashlib.sha256(target.read_bytes()).hexdigest(),flush=True)
    fixtures[fps]=target
ok=True
for i in range(1,4):
    for fps in ((30,60) if i!=2 else (60,30)):
        for version in (['base','next'] if (i%2==1)==(fps==30) else ['next','base']):
            name=f'{fps}-{version}-{i}'
            cwd=root/'cases'/name
            cwd.mkdir(parents=True)
            test_project=cwd/fixtures[fps].name
            shutil.copyfile(fixtures[fps],test_project)
            record=out/(name+'.tsv')
            env=environment(cwd)
            env.update(BAE_CADENCE=str(record),BAE_COUNT=str(fps*6))
            log=cwd/'native.log'
            try:
                with log.open('wb') as stream:
                    r=sp.run([executables[version],'--log','info,wgpu_core=warn,wgpu_hal=warn,naga=warn,winit=warn',test_project],
                        cwd=cwd,env=env,stdout=stream,stderr=sp.STDOUT,timeout=240)
            finally:
                lines=[]
                for l in [log,*(Path(env['BAE_HOME'])/'logs').glob('*.log')]:
                    lines.extend(l.read_text(errors='replace').splitlines())
                text='\n'.join(x[:300] for x in lines if any(k in x for k in ('cadence','window surface:','adapter:','panicked',' ERROR ','warning:')))[-5000:]
                (out/(name+'.log')).write_text(text,encoding='utf-8')
                if not record.is_file(): print(text[-1300:],flush=True)
            if not record.is_file() or r.returncode:
                raise RuntimeError(f'{name} failed to finish, exit {r.returncode}')
            result=read(record,fps)
            ok &= result['display']['seen']>=2 and result['draw']['seen']>0
if not ok: raise RuntimeError("Display timestamps not available")
