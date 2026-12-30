from pathlib import Path
import subprocess
import os

out = Path("results/old.log")
def run(exe, args, home):
    cmd = [str(exe), "plugin", *args, "--json"]
    result = subprocess.run(cmd, text=True, capture_output=True, timeout=60, encoding="utf-8", errors="replace",
                            env={**os.environ,"BAE_HOME":str(Path("work", home).resolve())})
    print(args[0], result.returncode, result.stdout[:500],result.stderr[-300:])
    with out.open("a",encoding="utf-8") as file:
        file.write(result.stdout+"\n"+result.stderr[-500:]+"\n")
    return result

sample = Path("work/stagger.baeplugin").resolve()
packed = run("target/debug/bae.exe", ["pack", "plugins/examples/stagger", "-o", str(sample)], "pack")
assert packed.returncode == 0 and sample.is_file()
old = next(Path("work/old").rglob("bae.exe"))
result = run(old, ["install",str(sample)], "older")
assert result.returncode and any(key in result.stdout+result.stderr for key in ("file_not_allowed","0.2.14","kind of file"))
assert not list(Path("work/older/plugins").rglob("index.html"))
