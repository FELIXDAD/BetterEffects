"""Measure the application first, then build a timing executable in the same profile."""
import hashlib, json, os, shutil, subprocess as sp, sys, time
from pathlib import Path

kit = Path(__file__).resolve().parent
root = Path(os.environ["RUNNER_TEMP"])
report = root / 'first'
report.mkdir(exist_ok=True)
target = 'x86_64-pc-windows-msvc'
app = Path('apps/bae/Cargo.toml')
lock = Path('Cargo.lock')
probe = app.parent/'reclaim.rs'
tls = app.parent/'handshake.rs'
def instrument():
    original = app.read_text()
    extra = ''.join(f'{name}.workspace = true\n' for name in
                    'bae-app bae-model bae-motion bae-plugin bae-effects bae-host serde_json'.split())
    win = ("""[target.'cfg(windows)'.dependencies]
native-tls = { version = "0.2.18", default-features = false }
sha2 = { version = "0.11.1", default-features = false }
""")
    app.write_text(original.replace('[dependencies]\n', '[dependencies]\n'+extra)
        + '\n[[bin]]\nname="reclaim"\npath="reclaim.rs"\n'+win)
    shutil.copyfile(kit/'bench.rs',probe)
    code = Path('crates/bae-platform/src/invitation/tls.rs').read_text(encoding='utf-8')
    tls.write_text(code[:code.index('pub struct Verified')] + (kit/'handshake.rs').read_text(),encoding='utf-8')

variant=sys.argv[1]
if variant=='check':
    instrument()
    sys.exit(0)
assert sys.platform=='win32' and 'RUSTFLAGS' not in os.environ
source=sp.check_output(['git','rev-parse','HEAD'],text=True).strip()
assert not sp.check_output(['git','diff','--name-only','HEAD'])
os.environ['BAE_BUILD_SHA']=source
if variant=='base':
    sp.run(['cargo','fetch','--locked','--target',target],check=True)
    (report/'rustc.txt').write_bytes(sp.check_output(['rustc','-vV']))
folders=list((Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))/'registry/src').iterdir())
assert folders
flags=','.join(f"'--remap-path-prefix={d}='" for d in folders)
command=['cargo','build','--release','-p','bae','--config',f'target.{target}.rustflags=[{flags}]']
size=report/f'{variant}-xtask.json'
result=sp.run(['cargo','xtask','size','--no-breakdown','--json',str(size)])
meta=json.loads(size.read_text())
assert meta['target']==target and meta['profile']=='release' and meta['version']=='0.2.19'
assert meta['enforced'] and meta['pass']==meta['within_budget']==(result.returncode==0)
program=Path(meta['binary'])
binary=program.read_bytes()
assert len(binary)==meta['bytes']==meta['built_bytes']
assert source.encode() in binary
data=dict(sha=source,bytes=len(binary),hash=hashlib.sha256(binary).hexdigest())
print(variant,data)
(report/f'{variant}.json').write_text(json.dumps(data))
shutil.copyfile(program,kit/f'{variant}.exe')
if variant!='sort':
    prior=app.read_bytes(),lock.read_bytes()
    try:
        instrument()
        sp.run(command+['--offline','--bin','reclaim'],check=True)
        shutil.copyfile('target/release/reclaim.exe',kit/f'{variant}-probe.exe')
    finally:
        app.write_bytes(prior[0])
        lock.write_bytes(prior[1])
        probe.unlink(missing_ok=True)
        tls.unlink(missing_ok=True)
