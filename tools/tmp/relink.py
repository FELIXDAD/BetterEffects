"""relink.py <link command as rustc printed it> <out folder>: links the program again in several ways.

The object files are still there (-C save-temps). Prints the size of each."""
import os, pathlib, re, shlex, subprocess, sys, time

text = open(sys.argv[1], encoding="utf-8", errors="replace").read()
line = max((l for l in text.splitlines() if "/OUT:" in l.upper() or "linker-arguments" in l), key=len)
out = pathlib.Path(sys.argv[2]).resolve(); out.mkdir(exist_ok=True)
args = re.findall(r'"((?:[^"\\]|\\.)*)"', line) or shlex.split(line, posix=False)
args = [a.replace("\\\\", "\\") for a in args]
print(len(args), "arguments;", args[0], [a for a in args if a.upper().startswith(("/OPT", "/DEBUG", "/DELAY", "/MANIFEST"))])
if len(args) < 6:  # a file of arguments
    f = next(a for a in args if a.startswith("@"))[1:]
    raw = open(f, "rb").read(); s = raw.decode("utf-16") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode()
    args = [args[0]] + [a.strip().strip('"').replace("\\\\", "\\") for a in s.splitlines() if a.strip()]
linker, rest = args[0], [a for a in args[1:] if not re.match(r"/(OUT|PDB|MAP|OPT|PDBALTPATH):", a, re.I) and not a.upper().startswith("/NATVIS")]
sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True).stdout.strip()
lld = next(pathlib.Path(sysroot).rglob("rust-lld.exe"), None)
print("lld", lld)
def link(name, tool, more):
    exe = out / f"{name}.exe"; rsp = out / f"{name}.rsp"
    extra = [f"/OUT:{exe}", f"/PDB:{out / (name + '.pdb')}", f"/MAP:{out / (name + '.map')}", *more]
    rsp.write_text("\n".join('"' + a + '"' for a in rest + extra), encoding="utf-16")
    began = time.time()
    p = subprocess.run([*tool, f"@{rsp}"], capture_output=True, text=True, errors="replace")
    if p.returncode: print("FAILED", name, p.returncode, (p.stdout + p.stderr)[-3000:]); return
    print(f"SIZE {name} {exe.stat().st_size} in {time.time() - began:.0f} s", flush=True)
for n in (1, 2, 4, 10): link(f"icf{n}", [linker], ["/OPT:REF", f"/OPT:ICF={n}"])
if lld:
    link("lld", [str(lld), "-flavor", "link"], ["/OPT:REF", "/OPT:ICF"])
    link("lldtail", [str(lld), "-flavor", "link"], ["/OPT:REF", "/OPT:ICF", "/OPT:LLDTAILMERGE"])
for f in out.glob("*.pdb"): f.unlink()
