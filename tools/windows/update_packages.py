import os, subprocess, zipfile
from pathlib import Path
for suffix, folder in [(13, "old13"), (14, "new")]:
    base = Path(folder)
    name = Path(f"p{suffix}/BAE-0.2.{suffix}-x86_64-windows.zip")
    name.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(name, "w", zipfile.ZIP_DEFLATED, compresslevel=2) as z:
        for path in sorted(base.rglob("*")):
            if path.is_file():
                z.write(path, path.relative_to(base).as_posix())
    subprocess.run(["./xt.exe", "list", "--check", str(name)], check=True)
    print(name, name.stat().st_size)
