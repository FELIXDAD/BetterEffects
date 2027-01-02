"""Build only after the unmodified pair was measured. Do not mix timing code into the application."""
from pathlib import Path
import hashlib, json, os, shutil, statistics as stats, subprocess as sp, sys

kit=Path(__file__).resolve().parent
mode,stage,*labels=sys.argv[1:]
assert mode in ('keys','masks')
out=Path(os.environ['RUNNER_TEMP'])/'sizes'
out.mkdir(exist_ok=True)
if stage=='build' or stage=='check':
    manifest=Path('apps/bae/Cargo.toml')
    entry=manifest.parent/'probe019.rs'
    lock=Path('Cargo.lock')
    assert not entry.exists()
    before=manifest.read_bytes(),lock.read_bytes()
    try:
        extra='bae-anim'
        names=['bae-model','bae-motion','serde_json',extra]
        if mode=='masks':names+=['bae-gpu','bae-render','glam']
        doc=manifest.read_text(encoding='utf-8')
        doc=doc.replace('[dependencies]\n','[dependencies]\n'+''.join(n+'.workspace = true\n' for n in names))
        doc+='\n[[bin]]\nname="probe019"\npath="probe019.rs"\n'
        manifest.write_text(doc,encoding='utf-8')
        shutil.copyfile(kit/(mode+'-probe.rs'),entry)
        if mode=='keys' and 'fn by_time(' in Path('crates/bae-model/src/attr.rs').read_text():
            entry.write_text(entry.read_text().replace("= existing.collect();","= Keyframe::by_time(existing.collect());"))
        if stage=='check':
            sp.run(['cargo','--config',str(kit/'fast.toml'),'run','-p','bae','--bin','probe019'],check=True)
        else:
            assert sys.platform=='win32' and len(labels)==1
            dirs=(Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))/'registry/src').iterdir()
            flags=','.join(f"'--remap-path-prefix={d}='" for d in dirs)
            assert flags
            sp.run(['cargo','build','--release','-p','bae','--bin','probe019','--offline','--config',f'target.x86_64-pc-windows-msvc.rustflags=[{flags}]'],check=True)
            shutil.copyfile('target/release/probe019.exe',kit/f'{labels[0]}.exe')
    finally:
        manifest.write_bytes(before[0])
        lock.write_bytes(before[1])
        entry.unlink(missing_ok=True)
else:
    assert stage=='compare'
    import ctypes
    k=ctypes.windll.kernel32
    k.GetCurrentProcess.restype=ctypes.c_void_p
    k.SetProcessAffinityMask.argtypes=[ctypes.c_void_p,ctypes.c_size_t]
    k.GetProcessAffinityMask.argtypes=[ctypes.c_void_p,ctypes.POINTER(ctypes.c_size_t),ctypes.POINTER(ctypes.c_size_t)]
    process=k.GetCurrentProcess()
    allowed, system=ctypes.c_size_t(),ctypes.c_size_t()
    locked=bool(k.GetProcessAffinityMask(process,ctypes.byref(allowed),ctypes.byref(system)) and allowed.value and k.SetProcessAffinityMask(process,allowed.value & -allowed.value))
    print("Process affinity mask:",allowed.value,"pinned:",locked,flush=True)
    def trial(label):
        text=sp.check_output([kit/(label+'.exe')],text=True)
        ns={name:int(time) for name,time in map(str.split,text.splitlines())}
        assert len(ns)==(4 if mode=='keys' else 2) and min(ns.values())>0
        return ns
    hashes={}
    for label in labels:
        if mode=='masks':
            dump=sp.check_output([kit/(label+'.exe'),'dump'])
            assert len(dump)==260*200*16*8
            hashes[label]=hashlib.sha256(dump).hexdigest()
        trial(label)
    print('Raw pixel digests:',hashes)
    assert len(set(hashes.values()))<=1
    runs=[]
    for n in range(20):
        order=labels if n%2==0 else labels[::-1]
        runs.append({v:trial(v) for v in order})
        if n%5==4:print('pairs',n+1)
    metrics={}
    for label in labels[1:]:
        metrics[label]={}
        for key in runs[0][label]:
            a,b=(stats.median(r[v][key] for r in runs) for v in (labels[0],label))
            metrics[label][key]=dict(before_ns=a,after_ns=b,change_pct=100*(b/a-1),
                paired_median_pct=100*stats.median(r[label][key]/r[labels[0]][key]-1 for r in runs))
        print(label,metrics[label])
    (out/(mode+'-times.json')).write_text(json.dumps(dict(metrics=metrics,hashes=hashes,runs=runs,pinned=locked),indent=2))
