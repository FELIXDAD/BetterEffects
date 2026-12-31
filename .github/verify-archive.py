"""Validate the application and runner in the closed Windows test archive."""
from pathlib import Path
import hashlib,zipfile,sys
dist=Path("target/dist")
dist.mkdir(parents=True,exist_ok=True)
bins=["bae.exe","bae-aex-runner.exe"]
stack=Path("measured/stack")
for name in bins:
    assert (stack/name).read_bytes()==(Path("target/release")/name).read_bytes()
if "--portable" in sys.argv:
    archive=dist/"BAE-SDK-comparison-x86_64-windows.zip"
    with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_DEFLATED) as z:
        for name in bins:
            z.write(stack/name,name)
        for file in ("LICENSE","README.md"):
            z.write(file,file)
        z.writestr("SDK-test-only.txt","Unofficial SDK comparison build. Both executables must be kept together.\n"+Path(".github/stack.txt").read_text())
else:
    archive,=dist.glob("BAE-*-x86_64-windows.zip")
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    for name in bins:
        assert z.namelist().count(name)==1
        data=z.read(name)
        assert data==(stack/name).read_bytes()
        print(name,len(data),hashlib.sha256(data).hexdigest())
print(archive,archive.stat().st_size)
digest=hashlib.sha256(archive.read_bytes()).hexdigest()
print(digest)
(dist/"SHA256SUMS").write_text(f"{digest}  {archive.name}\n",encoding="ascii")
