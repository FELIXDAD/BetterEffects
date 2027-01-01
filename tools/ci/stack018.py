"""Compare consecutive release builds on one machine. Never create an installer."""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import traceback

kit = Path(__file__).resolve().parent
tmp = kit.parent
report = tmp / 'report'
rows = dict(line.split('\t')[:2] for line in (kit / 'stack018.tsv').read_text().splitlines())
mac = sys.platform == 'darwin'
os.environ['BAE_HOME'] = str(tmp / 'home-018')
Path(os.environ['BAE_HOME']).mkdir(exist_ok=True)
if mac:
    assert platform.machine() == 'arm64'
    os.environ['RUSTFLAGS'] = (f'--remap-path-prefix={Path.home()}/.cargo=/cargo '
                               f'--remap-path-prefix={Path.cwd()}=/bae '
                               f'--remap-path-prefix={Path.home()}=/home')


def run(*args):
    return subprocess.run(args, check=True)


def measure(name):
    sha = rows[name]
    dest = report / name
    dest.mkdir(parents=True, exist_ok=True)
    run('git', 'switch', '--quiet', '--detach', sha)
    assert subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip() == sha
    os.environ['BAE_BUILD_SHA'] = sha
    path = dest / 'xtask.json'
    result = subprocess.run(['cargo', 'xtask', 'size', '--no-breakdown', '--json', path])
    data = json.loads(path.read_text(encoding='utf-8'))
    if result.returncode and data['within_budget']:
        result.check_returncode()
    main = Path(data['binary'])
    runner = main.with_name('bae-aex-runner' + main.suffix)
    stats = []
    hashes = []
    for src in [main, runner]:
        program = src
        if mac:
            program = tmp / 'measure' / src.name
            program.parent.mkdir(exist_ok=True)
            shutil.copyfile(src, program)
            program.chmod(0o755)
            run('codesign', '-f', '-s', '-', '--pagesize', '16384', program)
            run('codesign', '--verify', '--strict', program)
            code = subprocess.check_output(['codesign', '-dvvvv', program],
                                           stderr=subprocess.STDOUT, text=True)
            (dest / (src.name + '.signature')).write_text(code)
            assert 'Page size=16384' in code
        elif name in ['mcp', 'combined']:
            directory = tmp / 'programs' / name
            directory.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, directory)
        blob = program.read_bytes()
        stats.append(len(blob))
        hashes.append(hashlib.sha256(blob).hexdigest() + '  ' + src.name)
        if src == main:
            assert sha.encode() in blob, 'stale build identifier'
            assert len(blob) == data['bytes'], (len(blob), data['bytes'])
    (dest / 'hash').write_text('\n'.join(hashes) + '\n')
    line = '\t'.join(map(str, [name, sha, *stats, data['bytes']]))
    print(line)
    for output in (report / 'bytes.tsv', Path(os.environ['GITHUB_STEP_SUMMARY'])):
        with output.open('a') as f:
            print(line, file=f)


failed = []
for name in sys.argv[1:]:
    print('::group::' + name + ' ' + rows[name])
    try:
        measure(name)
    except Exception:
        traceback.print_exc()
        failed.append(name)
        print('::error::Failed to measure ' + name)
    finally:
        print('::endgroup::')
if failed:
    sys.exit('Incomplete layers: ' + ', '.join(failed))
