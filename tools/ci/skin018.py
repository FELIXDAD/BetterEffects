"""Measure consecutive release artifacts on one host, retaining no executable."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import platform

kit = Path(__file__).resolve().parent
os.environ['RUSTC_WRAPPER'] = str(kit / 'map.exe')
home = kit / 'profile'
home.mkdir(exist_ok=True)
os.environ['BAE_HOME'] = str(home)
target, sha = sys.argv[1:]
mac = sys.platform == 'darwin'
if mac:
    assert platform.machine() == 'arm64'
    os.environ['RUSTFLAGS'] = (f'--remap-path-prefix={Path.home()}/.cargo=/cargo '
                               f'--remap-path-prefix={Path.cwd()}=/bae '
                               f'--remap-path-prefix={Path.home()}=/home')
dest = kit.parent / 'sizes' / target
dest.mkdir(parents=True, exist_ok=True)
subprocess.run(['git', 'switch', '--quiet', '--detach', sha], check=True)
assert subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip() == sha
os.environ['BAE_BUILD_SHA'] = sha
report = dest / 'xtask.json'
status = subprocess.run(['cargo', 'xtask', 'size', '--no-breakdown', '--json', report])
data = json.loads(report.read_text(encoding='utf-8'))
if status.returncode and data['within_budget']:
    status.check_returncode()
exe = Path(data['binary'])
assert exe.stat().st_size == data['built_bytes'] and sha.encode() in exe.read_bytes()
if not mac:
    assert data['bytes'] == data['built_bytes']
(dest / 'commit').write_text(sha + '\n')
(dest / 'hash').write_text(hashlib.sha256(exe.read_bytes()).hexdigest() + '\n')
print(target, sha, data['bytes'])
if target.startswith('stroke'):
    sys.exit(0)
shutil.move('bae.map', dest / 'bae.map')
if mac:
    sys.exit(0)
pdb = exe.with_suffix('.pdb')
subprocess.run([sys.executable, kit / 'skin018_symbols.py', dest, pdb], check=True)
subprocess.run([sys.executable, kit / 'skin018_lines.py', dest, pdb], check=True)
