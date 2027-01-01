"""Repeat the native link on identical object files. No changes to the measured app runs."""
import os,subprocess as sp
from pathlib import Path
kit=Path(__file__).resolve().parent
vswhere=Path(os.environ['ProgramFiles(x86)'])/'Microsoft Visual Studio/Installer/vswhere.exe'
vs=Path(sp.check_output([vswhere,'-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationPath'],text=True).strip())
ver=(vs/'VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt').read_text().strip()
link=vs/'VC/Tools/MSVC'/ver/'bin/Hostx64/x64/link.exe'
assert link.is_file()
out=kit.parent/'link-times.txt'
driver=kit/'link.exe'
sp.run(['rustc','--edition=2024',kit/'measure-link.rs','-o',driver],check=True)
target='x86_64-pc-windows-msvc'
folders=(Path(os.environ.get('CARGO_HOME',Path.home()/'.cargo'))/'registry/src').iterdir()
flags=','.join(f"'--remap-path-prefix={d}='" for d in folders)
env=dict(os.environ,ACTUAL_LINK=str(link),LINK_TIMES=str(out),BAE_BUILD_SHA=sp.check_output(['git','rev-parse','HEAD'],text=True).strip())
sp.run(['cargo','rustc','--locked','--release','-p','bae','--bin','bae',
        '--config', f'target.{target}.rustflags=[{flags}]','--',f'-Clinker={driver}'],env=env,check=True)
print(out.read_text())
print('Final release bytes:', Path('target/release/bae.exe').stat().st_size)
assert len(out.read_text().splitlines())==5
