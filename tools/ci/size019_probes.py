"""One independent Windows release experiment. Do not edit the production profile."""
from pathlib import Path
import os, re, json, hashlib, subprocess as sp, sys, time, tomllib

label = sys.argv[1]
assert sys.platform == 'win32' and 'RUSTFLAGS' not in os.environ
triple = 'x86_64-pc-windows-msvc'
root = Path(os.environ['RUNNER_TEMP'])
out = root / 'reports' / label
out.mkdir(parents=True, exist_ok=True)
manifest = Path('Cargo.toml')
original = manifest.read_bytes()
cfg = original.decode()
profile = tomllib.loads(cfg)['profile']['release']['package']
levels = {
    'base': [],
    'family': [p['name'] for p in tomllib.loads(Path('Cargo.lock').read_text())['package']
               if p['name'].startswith('loro') or p['name'] in ['generic-btree','serde_columnar']],
    'inputs': ['rust-motion-psd','ruzstd','keyboard-types'],
}
assert len(levels['family']) == 10
for name in levels[label]:
    assert name not in profile
    cfg += f'\n[profile.release.package.{name}]\nopt-level = "s"\n'
if label == 'base':
    sp.run(['cargo', 'fetch', '--locked', '--target', triple], check=True)
    (out / 'toolchain').write_bytes(sp.check_output(['rustc', '-vV']))
    (out / 'tree').write_bytes(sp.check_output(['cargo','tree','-p','bae','--locked','-e','normal','--target',triple,'--prefix','none']))
home = Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))
folders = list((home/'registry/src').iterdir())
assert folders
flags = ','.join(f"'--remap-path-prefix={d}='" for d in folders)
args = ['cargo','rustc','--locked','--release','-p','bae','--bin','bae',
        '--config', f'target.{triple}.rustflags=[{flags}]']
try:
    manifest.write_bytes(cfg.encode())
    start=time.perf_counter()
    sp.run(args,check=True)
    elapsed=time.perf_counter()-start
finally:
    manifest.write_bytes(original)
exe = Path('target/release/bae.exe')
data = exe.read_bytes()
assert os.environ['BAE_BUILD_SHA'].encode() in data
report = dict(label=label, sha=os.environ['BAE_BUILD_SHA'], bytes=len(data), elapsed=elapsed,
              hash=hashlib.sha256(data).hexdigest(), variants=levels[label],
              links=[])
if label != 'base':
    report['saved'] = json.loads((out.parent/'base'/'size.json').read_text())['bytes'] - len(data)
print(report)
(out / 'size.json').write_text(json.dumps(report,indent=2))
if sp.run([sys.executable, root/'size019_symbols.py',out,exe.with_suffix('.pdb')]).returncode:
    print('::warning::PDB unavailable')
