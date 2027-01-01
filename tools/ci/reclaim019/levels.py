"""Measure Loro first, preserving the original profile for all unrelated crates."""
import hashlib, json, os, shutil, subprocess as sp, sys
from pathlib import Path
kit=Path(__file__).resolve().parent
out=kit.parent/'first'
out.mkdir(exist_ok=True)
target='x86_64-pc-windows-msvc'
folders=(Path(os.environ.get('CARGO_HOME', Path.home()/'.cargo'))/'registry/src').iterdir()
flags=','.join(f"'--remap-path-prefix={d}='" for d in folders)
assert flags and 'RUSTFLAGS' not in os.environ
args=['cargo','build','--release','-p','bae','--config',f'target.{target}.rustflags=[{flags}]']
manifest=Path('Cargo.toml')
original=manifest.read_bytes()
app=Path('apps/bae/Cargo.toml')
lock=Path('Cargo.lock')
family='loro-internal generic-btree loro-common loro-delta loro loro-kv-store loro-rle loro-thunderdome loro_fractional_index serde_columnar'.split()
variants={
  'base':[], 'loro':family,
  'internal3':[n for n in family if n!='loro-internal'],
  'tree_delta':['generic-btree','loro-delta'],
  'inputs':['rust-motion-psd','ruzstd','keyboard-types'],
  'ai':['bae-interop-ai'],
  'psd':['bae-interop-psd'],
}
def configure(level):
    opt='z' if level in ('ai','psd') else 's'
    text=original.decode()
    for name in variants[level]:
        assert f'[profile.release.package.{name}]' not in text
        text+=f'\n[profile.release.package.{name}]\nopt-level = "{opt}"\n'
    manifest.write_bytes(text.encode())
def build(level):
    configure(level)
    sp.run(args+['--offline','--bin','reclaim'],check=True)
    shutil.copyfile('target/release/reclaim.exe',kit/f'{level}-probe.exe')
def compare(level,mode):
    sp.run([sys.executable,'-u',kit/'compare.py','base',level,mode],check=True)
    return json.loads((out/f'base-{level}-{mode}.json').read_text())['metrics']
def size(level):
    configure(level)
    sp.run(args+['--locked','--bin','bae'],check=True)
    binary=Path('target/release/bae.exe').read_bytes()
    sha=os.environ['BAE_BUILD_SHA']
    assert sha.encode() in binary
    data={'bytes':len(binary),'sha':sha,'hash':hashlib.sha256(binary).hexdigest(),'levels':variants[level]}
    (out/f'fallback-{level}.json').write_text(json.dumps(data))
    print(level,data,flush=True)
files=[manifest,app,lock]
prior={path:path.read_bytes() for path in files}
winner=None
try:
    sp.run([sys.executable,kit/'build.py','check'],check=True)
    build('base')
    for level in ['loro','internal3','tree_delta']:
        build(level)
        results=compare(level,'loro')
        assert len(results)==5
        if all(r['change_pct']<=1.0 for r in results.values()):
            winner=level
            break
    for level in ('inputs','ai','psd'):
        build(level)
        compare(level,'imports')
finally:
    for path,content in prior.items():
        path.write_bytes(content)
    for name in ['reclaim.rs','handshake.rs']:
        (app.parent/name).unlink(missing_ok=True)
if winner in ('internal3','tree_delta'):
    try:
        size('base')
        size(winner)
    finally:
        manifest.write_bytes(original)
