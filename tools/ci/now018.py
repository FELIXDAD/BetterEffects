"""Measure a reviewed release head, preserving only figures and symbol ranges."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess as sp
import sys

kit = Path(__file__).resolve().parent
root = kit.parent / 'sizes'
home = kit.parent / 'isolated'
home.mkdir(exist_ok=True)
os.environ['BAE_HOME'] = str(home)
label, source = sys.argv[1:]


def git(*args):
    return sp.check_output(['git', *args], text=True).strip()


if source in ['next/0.2.18', 'market/integration-018']:
    git('fetch', '--depth=1', '--no-tags', 'origin', 'refs/heads/' + source)
    sha = git('rev-parse', 'FETCH_HEAD')
else:
    sha = git('rev-parse', source + '^{commit}')
assert len(sha) == 40
git('switch', '--quiet', '--detach', sha)
assert git('rev-parse', 'HEAD') == sha
print('Measuring', label, sha)
dest = root / label
dest.mkdir(parents=True, exist_ok=True)
(dest / 'commit').write_text(sha + '\n')
fingerprint = git('ls-tree', 'HEAD', '--', 'Cargo.toml', 'Cargo.lock', '.cargo',
                  'apps', 'crates', 'services', 'assets', 'vendor', 'xtask')
(dest / 'source').write_text(fingerprint + '\n')
for previous in root.glob('*/source'):
    if previous.parent != dest and previous.read_text().strip() == fingerprint:
        if (previous.parent / 'hash').exists():
            (dest / 'unchanged').write_text(previous.parent.name + '\n')
            print('Source already measured at', previous.parent.name)
            sys.exit(0)
os.environ['BAE_BUILD_SHA'] = sha
if sys.platform == 'darwin':
    assert platform.machine() == 'arm64'
    os.environ['RUSTFLAGS'] = (f'--remap-path-prefix={Path.home()}/.cargo=/cargo '
                               f'--remap-path-prefix={Path.cwd()}=/bae '
                               f'--remap-path-prefix={Path.home()}=/home')
report = dest / 'xtask.json'
status = sp.run(['cargo', 'xtask', 'size', '--no-breakdown', '--json', report])
meta = json.loads(report.read_text(encoding='utf-8'))
if status.returncode and meta['within_budget']:
    status.check_returncode()
exe = Path(meta['binary'])
assert meta['profile'] == 'release' and exe.stat().st_size == meta['built_bytes']
assert sha.encode() in exe.read_bytes()
runner = exe.with_name('bae-aex-runner' + exe.suffix)
hashes = []
for binary in (exe, runner):
    file = binary
    if sys.platform == 'darwin':
        file = home / binary.name
        shutil.copy2(binary, file)
        sp.run(['codesign', '-f', '-s', '-', '--pagesize', '16384', file], check=True)
        sp.run(['codesign', '--verify', '--strict', file], check=True)
    data = file.read_bytes()
    if binary == exe:
        assert len(data) == meta['bytes']
    hashes.append(f'{hashlib.sha256(data).hexdigest()} {len(data)} {binary.name}')
(dest / 'hash').write_text('\n'.join(hashes) + '\n')
print(sha, *hashes, sep='\n')
if sys.platform == 'win32':
    pdb = exe.with_suffix('.pdb')
    if not pdb.exists():
        pdb = exe.parent / 'deps' / pdb.name
    for script in ('now018_symbols.py', 'now018_lines.py'):
        outcome = sp.run([sys.executable, kit / script, dest, pdb])
        if outcome.returncode:
            print('::warning::Symbol detail unavailable for ' + script)
