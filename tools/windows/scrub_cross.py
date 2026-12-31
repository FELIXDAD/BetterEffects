import os,subprocess,sys
from pathlib import Path
assert os.environ['GITHUB_ACTIONS']=='true'
root=Path('log');root.mkdir()
program=Path('tools/windows')
for variant in (['full','strip','clean','warm'] if sys.argv[1]=='left' else ['strip','full','normal','warm']):
    env=os.environ.copy()
    if variant in ['full','clean']: env['BAE_AEX_ONLY_PLUGIN_PATH']='1'
    if variant=='warm': env['WARM']='1'
    path='rc_mouse' if variant in ['strip','clean'] else 'scrub_final'
    print('Starting',variant,flush=True)
    tag=root/variant
    with open(root/(variant+'.txt'),'w') as log:
        proc=subprocess.run([sys.executable,'-u',program/(path+'.py')],env=env,stdout=log,stderr=subprocess.STDOUT,timeout=200)
    print(variant,proc.returncode,(root/(variant+'.txt')).read_text()[-580:])
    if Path('results').exists():
        (Path('results/solid') if Path('results/solid').exists() else Path('results')).rename(tag)
        if Path('results').exists(): Path('results').rmdir()
        (root/(variant+'.txt')).rename(tag/'stdout.txt')
