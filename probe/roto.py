import sys, subprocess as sp
from pathlib import Path
p=sp.run([str(Path('roto.exe').resolve()),'--nocapture','--test-threads=1'],creationflags=sp.CREATE_NO_WINDOW,capture_output=True)
print((p.stdout+p.stderr).decode('utf-8','replace'),flush=True)
sys.exit(p.returncode)
