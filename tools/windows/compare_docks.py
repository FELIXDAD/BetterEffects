from pathlib import Path
import sys
import subprocess
from seal_package import earlier, unpack
root = Path("dock").resolve()
root.mkdir()
archive, = Path("package").rglob("*-windows.zip")
bins = [("0.2.13", earlier(root)), ("0.2.14", unpack(archive,root/"now"))]
bad = False
for v, exe in bins:
    dest = root/v
    dest.mkdir()
    with (dest/"out.txt").open("w",encoding="utf-8") as log:
        version = subprocess.check_output([exe,"--version"], text=True).strip()
        assert v in version, version
        print(version, file=log, flush=True)
        cmd = [sys.executable,"-u",Path(__file__).with_name("docked_panel.py"),exe,dest,
               "--only","^(Preferences|Panel menu)$"]
        result = subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, timeout=960)
        bad |= bool(result.returncode)
    text = (dest/"out.txt").read_text(encoding="utf-8")
    print(v, "\n".join(line for line in text.splitlines() if line.startswith(("RESULT","FOCUS","TABLE"))))
    bad |= text.count("TABLE |")!=4
sys.exit(bad)
