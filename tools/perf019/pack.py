from pathlib import Path
import tempfile,subprocess,sys,os
dest,exe=map(lambda s: Path(s).resolve(),sys.argv[1:])
root=Path('crates/bae-effects')
name='build-script-build'+('.exe' if sys.platform=='win32' else '')
gen=max(Path('target').glob('**/bae-effects-*/'+name),key=lambda p:p.stat().st_mtime).resolve()
pack=exe.read_bytes()
def emit(commit,stream):
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([gen],env=dict(os.environ,OUT_DIR=tmp),cwd=root,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,check=True)
        for fname in ('shaders.deflate','packages.deflate'):
            data=(Path(tmp)/fname).read_bytes()
            print(commit,fname,len(data),data in pack,sep='\t',file=stream)
with (dest/'blobs.tsv').open('w') as stream:
    emit(dest.name,stream)
    if dest.name=='after':
        path=root/'packages/immersive/shaders'
        prev=subprocess.check_output(['git','log','-1','--format=%H','--grep=Source: #3539']).decode().strip()
        assert prev
        try:
            subprocess.run(['git','restore','--source='+prev,'--',path],check=True)
            emit('blur',stream)
        finally:
            subprocess.run(['git','restore','--',path],check=True)
