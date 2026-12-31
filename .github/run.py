"""Run from the dedicated test folder with python -I -B run.py "C:\\...\\Saber.aex"."""
from pathlib import Path
import ctypes, hashlib, json, os, subprocess, sys, tempfile

def main():
    root=Path(__file__).resolve().parent
    if os.name!='nt':
        raise SystemExit('Windows only')
    if len(sys.argv)==1:
        print('SKIP: no installed Saber.aex specified')
        return
    if len(sys.argv)!=2:
        raise SystemExit('Specify exactly one local installed Saber.aex')
    plugin=Path(sys.argv[1])
    if not plugin.is_absolute() or plugin.name.lower()!='saber.aex' or len(plugin.drive)!=2 or ctypes.windll.kernel32.GetDriveTypeW(str(plugin.anchor))!=3:
        raise SystemExit('Expected the installed Saber.aex on a local fixed drive')
    if not plugin.is_file():
        print('SKIP: Saber.aex not installed at the given path')
        return
    plugin=plugin.resolve(strict=True)
    if plugin.name.lower()!='saber.aex' or len(plugin.drive)!=2 or ctypes.windll.kernel32.GetDriveTypeW(str(plugin.anchor))!=3:
        raise SystemExit('Invalid resolved path')
    if root==plugin.parent or root in plugin.parents or plugin.parent in root.parents:
        raise SystemExit('Keep the package separate from the installed plug-in')
    if not root.is_relative_to(Path(r'E:\05_Orca')) or len(root.parts)<4:
        raise SystemExit('Extract into a dedicated subfolder of the Orca project')
    for name in ['half.exe','bae-aex-runner.exe','summary.py','run.py']:
        found=hashlib.sha256((root/name).read_bytes()).hexdigest()
        if found+' *'+name not in (root/'checksums.txt').read_text().splitlines():
            raise SystemExit('Hash mismatch: '+name)
    work=Path(tempfile.mkdtemp(prefix='result-',dir=root))
    print('Results:',work.name,flush=True)
    env={k:v for k,v in os.environ.items() if not k.upper().startswith(('BAE_','WGPU_','CANCEL_ONE','OLD_CONTROL'))}
    for key in ['TMP','TEMP','TMPDIR','BAE_HOME','LOCALAPPDATA','APPDATA','CUDA_CACHE_PATH','HOME','USERPROFILE']:
        folder=work/key
        folder.mkdir()
        env[key]=str(folder)
    env.update(BAE_AEX_RUNNERS='1',BAE_GPU_VALIDATION='0',BAE_REQUIRE_GPU='1',BAE_GPU_BACKEND='dx12',WGPU_DX12_COMPILER='fxc',
               BAE_SABER_FILE=str(plugin),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_RUNNER=str(root/'bae-aex-runner.exe'),RUN_SABER='1')
    report=work/'real.log'
    with report.open('xb') as log:
        proc=subprocess.Popen([str(root/'half.exe'),'--exact','thin_core_half_resolution','--test-threads=1','--nocapture'],
            cwd=work,env=env,stdout=log,stderr=subprocess.STDOUT,stdin=subprocess.DEVNULL)
        print('Test PID',proc.pid,flush=True)
        try:
            proc.wait(timeout=180)
        finally:
            if proc.poll() is None:
                subprocess.run([str(Path(os.environ['SystemRoot'])/'System32/taskkill.exe'),'/PID',str(proc.pid),'/T','/F'],check=True)
                proc.wait(timeout=10)
    text=report.read_text(errors='replace')
    info=next((x for x in text.splitlines() if 'SABER_GPU ' in x),'')
    print(info or 'NOT TESTED: no GPU record')
    if 'ASK Half ' in text:
        with (work/'summary.txt').open('x') as out:
            result=subprocess.run([sys.executable,'-I','-B',str(root/'summary.py'),str(report)],cwd=work,env=env,stdout=out,stderr=subprocess.STDOUT)
        print((work/'summary.txt').read_text(errors='replace'))
        if result.returncode:
            raise SystemExit('Incomplete scan: see result folder')
    if proc.returncode or 'test result: ok. 1 passed' not in text or 'vendor=0x10de' not in info or '5090' not in info:
        raise SystemExit('Test failed or not run: check real.log')
    rows=json.loads((work/'real.json').read_text())
    for res,count in [('Half',121),('Full',7),('Third',7)]:
        frames=[r for r in rows if r['res']==res and 'lit' in r]
        if len(frames)!=count or not all(r['lit'] and r['final'].endswith('false []') for r in frames):
            raise SystemExit('Incomplete or empty frames: '+res)
        print(res,'nonempty raw',sum(bool(r.get('raw')) for r in frames),'cached',sum(r.get('from_cache',False) for r in frames))
    print('PASS: 121 half and 14 control frames. Check RAW, CORE, REGION and cache events in real.log.')
if __name__=='__main__':
    main()
