"""Measure grouped profile changes against the same source, without making packages."""
from pathlib import Path
import os, json, shutil, subprocess as sp, sys, re

kit = Path(__file__).resolve().parent
root = kit.parent / 'sizes'
source, variant = sys.argv[1:]
out = root / variant
out.mkdir(parents=True, exist_ok=True)
manifest = Path('Cargo.toml')
original = sp.check_output(['git', 'show', source + ':Cargo.toml']).decode()
assert sp.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip() == source
contents = original
transport = ['native-tls', 'schannel', 'security-framework', 'data-encoding']
catalog = ['bae-catalog']
metadata = ['toml', 'toml_parser', 'toml_writer', 'winnow', 'semver', 'bae-plugin-manifest']
if variant != 'base':
    for name in transport:
        assert f'name = "{name}"' in Path('Cargo.lock').read_text(encoding='utf-8')
        assert f'[profile.release.package.{name}]' not in contents
        contents += f'\n[profile.release.package.{name}]\nopt-level = "s"\n'
    # Keep everything touched on project open/save out of the shippable group.
    for name in (catalog + metadata if variant == 'full' else []):
        pattern = r'(\[profile\.release\.package\.'+re.escape(name)+r'\]\s+opt-level = )"s"'
        contents, count = re.subn(pattern, r'\1"z"', contents)
        assert count == 1, name
try:
    manifest.write_bytes(contents.encode())
    (out / 'profile.diff').write_bytes(sp.check_output(['git', 'diff', '--', 'Cargo.toml']))
    sp.run([sys.executable, kit / 'now018.py', variant, source], check=True)
    data = json.loads((out / 'xtask.json').read_text())
    exe = Path(data['binary'])
    shutil.copy2(exe, kit / (variant + exe.suffix))
    if os.name == 'nt':
        # Reuse the exact release rlib of the application, not a second Cargo feature set.
        deps = exe.parent / 'deps'
        libraries = sorted(deps.glob('libbae_plugin-*.rlib'), key=lambda p:p.stat().st_mtime_ns)
        print('plug-in libraries', libraries)
        if libraries:
            cmd = ['rustc', '--edition=2024', '--crate-name', 'extension_load', str(kit/'bench018.rs'),
                   '--extern', 'bae_plugin=' + str(libraries[-1]), '-L', 'dependency='+str(deps),
                   '-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'panic=abort', '-C', 'lto=fat',
                   '-C', 'target-feature=+crt-static', '-C', 'link-arg=/NODEFAULTLIB:libucrt.lib',
                   '-C', 'link-arg=/DEFAULTLIB:ucrt.lib', '-o', str(kit/(variant+'-scan.exe'))]
            for p in (exe.parent/'build').glob('*/out'):
                cmd += ['-L', 'native='+str(p)]
            probe = sp.run(cmd, capture_output=True)
            (out/'probe.log').write_bytes(probe.stderr[:8192])
            if probe.returncode:
                print('::warning::Using the complete executable to time startup')
finally:
    manifest.write_bytes(original.encode())
