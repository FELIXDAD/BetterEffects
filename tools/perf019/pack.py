from pathlib import Path
import tempfile,subprocess,sys,os
root=Path("crates/bae-effects")
t=Path(os.environ["RUNNER_TEMP"])
dest=t/"results"/os.environ["LABEL"]
dest.mkdir(parents=True,exist_ok=True)
gen=Path((t/"generator.path").read_text())
def emit(commit,stream):
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([gen],env=dict(os.environ,OUT_DIR=tmp),cwd=root,stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,check=True)
        for fname in ('shaders.deflate','packages.deflate'):
            data=(Path(tmp)/fname).read_bytes()
            print(commit,fname,len(data),"rebuilt",sep='\t',file=stream)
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
