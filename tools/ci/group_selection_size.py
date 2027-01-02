"""Measure two release test binaries with the same host, toolchain and flags."""
from pathlib import Path
import hashlib, json, os, platform, shutil, subprocess as sp, sys, tarfile

def read(*cmd):
    return sp.check_output(cmd, text=True).strip()

label, expected = sys.argv[1:]
assert read('git', 'rev-parse', 'HEAD') == expected
assert not read('git', 'diff', '--name-only', 'HEAD')
os.environ['BAE_BUILD_SHA'] = expected
out = Path(os.environ['RUNNER_TEMP']) / 'reports' / label
out.mkdir(parents=True)
bin_dir = out.parent.parent / 'executables' / label
bin_dir.mkdir(parents=True)
mac = sys.platform == 'darwin'
target = 'aarch64-apple-darwin' if mac else 'x86_64-pc-windows-msvc'
args = []
if mac:
    assert platform.machine() == 'arm64'
    try:
        sdk = read('xcrun', '--sdk', 'macosx26.5', '--show-sdk-path')
    except sp.CalledProcessError:
        sdk = read('xcrun', '--sdk', 'macosx', '--show-sdk-path')
    os.environ.update(SDKROOT=sdk, MACOSX_DEPLOYMENT_TARGET='12.0',
        RUSTFLAGS=(f'--remap-path-prefix={Path.home()}/.cargo=/cargo '
                   f'--remap-path-prefix={Path.cwd()}=/bae --remap-path-prefix={Path.home()}=/home '
                   f'-Clink-arg=-isysroot{sdk} -Clink-arg=-Wl,-weak_framework,CoreAudio'))
    args = ['--target', target]
    (out / 'sdk.txt').write_text(sdk)
else:
    assert sys.platform == 'win32'
(out / 'commit').write_text(expected + '\n')
(out / 'rustc.txt').write_text(read('rustc', '-vV') + '\n')
# The two linkers receive identical options. MAP only writes a sidecar.
os.environ['_LINK_'] = '/MAP'
report = out / 'xtask.json'
r = sp.run(['cargo', 'xtask', 'size', *args, '--no-breakdown', '--json', report])
meta = json.loads(report.read_text(encoding='utf-8'))
assert meta['target'] == target and meta['profile'] == 'release' and meta['version'] == '0.2.19'
assert meta['enforced'] and meta['pass'] == meta['within_budget'] == (r.returncode == 0)
assert meta['headroom_bytes'] == meta['budget_bytes'] - meta['bytes']
exe = Path(meta['binary'])
assert exe.stat().st_size == meta['built_bytes']
assert expected.encode() in exe.read_bytes()
sums = []
for binary in (exe, exe.with_name('bae-aex-runner' + exe.suffix)):
    path = bin_dir / binary.name
    shutil.copy2(binary, path)
    if mac:
        assert read('lipo', '-archs', path) == 'arm64'
        sp.run(['codesign', '-f', '-s', '-', '--pagesize', '16384', path], check=True)
        sp.run(['codesign', '--verify', '--strict', path], check=True)
        (out / (binary.name + '.build')).write_text(read('vtool', '-show-build', path))
    data = path.read_bytes()
    if binary == exe:
        assert len(data) == meta['bytes']
    sums.append(f'{hashlib.sha256(data).hexdigest()} {len(data)} {path.name}')
(out / 'hash').write_text('\n'.join(sums) + '\n')
print(expected, *sums, sep='\n')

import re
maps = list(Path("target/release").rglob("bae*.map")) + list(Path(".").glob("bae*.map"))
if maps:
    path = max(maps, key=lambda p:p.stat().st_size)
    print("map",path.name,path.stat().st_size)
    symbols = {}
    for line in path.read_text(errors="replace").splitlines():
        m = re.match(r"\s+0001:([a-fA-F0-9]+)\s+([^\s]+)\s+[a-fA-F0-9]+\s+f",line)
        if m:
            symbols[int(m[1],16)] = m[2]
    addrs = sorted(symbols)
    with (out / 'motion.tsv').open('w',encoding='utf-8') as f:
        for i,j in zip(addrs,addrs[1:]):
            if any(k in symbols[i] for k in ('bae_ui_motion','bae_motion','CopiedContent','AttrSpec','PrimTree','attr_edit','AttrMap','serde_json')):
                print(j-i, symbols[i], sep='\t',file=f)
