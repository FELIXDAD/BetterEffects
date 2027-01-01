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
    'base': [], 'log': [], 'icf': [],
    'loro': 'loro-internal generic-btree loro-common loro-delta'.split(),
    'ui': ['bae-ui-motion'], 'ai': ['bae-interop-ai'], 'psd': ['bae-interop-psd'],
    'group': ('bae-motion bae-script bae-extendscript bae-aex bae-aex-host bae-effects '
              'bae-host bae-prefs bae-actions bae-app bae-i18n ufbx zip').split()
              + [name for name in profile if name.startswith('symphonia')],
}
if label == 'log':
    cfg, count = re.subn(r'(?m)^(log = .*?)release_max_level_debug', r'\1release_max_level_info', cfg)
    assert count == 1
    assert 'release_max_level_debug' in tomllib.loads(cfg)['workspace']['dependencies']['tracing']['features']
new_level = 's' if label == 'loro' else 'z'
for crate in levels[label]:
    if crate in profile:
        assert profile[crate]['opt-level'] == 's'
        pattern = rf'(\[profile.release.package.{re.escape(crate)}\]\s+opt-level = )"s"'
        cfg, count = re.subn(pattern, r'\1"z"', cfg)
        assert count == 1, crate
    else:
        assert label in ['loro', 'ai', 'psd']
        cfg += f'\n[profile.release.package.{crate}]\nopt-level = "{new_level}"\n'
assert all(tomllib.loads(cfg)['profile']['release']['package'][name]['opt-level']==new_level for name in levels[label])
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
if label == 'icf':
    args.extend(['--','-Clink-arg=/OPT:ICF=10'])
# Measure link.exe separately from LLVM optimization and rebuilding the dependency graph.
watch = """
$ErrorActionPreference = 'SilentlyContinue'
while ($true) {
    $jobs = Get-Process -Name link,lld-link,rust-lld
    foreach ($j in $jobs) {
        $started = $j.StartTime
        $exe = $j.ProcessName
        $pid2 = $j.Id
        if (!$started) { continue }
        $j.WaitForExit()
        $elapsed = ($j.ExitTime - $started).TotalMilliseconds
        if ($elapsed -gt 0) { "$exe $pid2 $elapsed" }
    }
    Start-Sleep -Milliseconds 80
}
"""
try:
    manifest.write_bytes(cfg.encode())
    with (out / 'links.txt').open('wb') as log:
        proc = sp.Popen(['pwsh','-NoProfile','-NonInteractive','-Command',watch],stdout=log)
        start = time.perf_counter()
        try:
            sp.run(args, check=True)
            elapsed = time.perf_counter() - start
        finally:
            time.sleep(.6)
            proc.terminate()
            proc.wait()
finally:
    manifest.write_bytes(original)
exe = Path('target/release/bae.exe')
data = exe.read_bytes()
assert os.environ['BAE_BUILD_SHA'].encode() in data
report = dict(label=label, sha=os.environ['BAE_BUILD_SHA'], bytes=len(data), elapsed=elapsed,
              hash=hashlib.sha256(data).hexdigest(), variants=levels[label],
              links=(out/'links.txt').read_text(encoding='utf-8-sig',errors='replace').splitlines())
if label != 'base':
    report['saved'] = json.loads((out.parent/'base'/'size.json').read_text())['bytes'] - len(data)
print(report)
(out / 'size.json').write_text(json.dumps(report,indent=2))
if sp.run([sys.executable, root/'size019_symbols.py',out,exe.with_suffix('.pdb')]).returncode:
    print('::warning::PDB unavailable')
