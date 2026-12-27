"""reorder.py <what rustc printed as its link command> <exe it made> <out folder> <name> <seed>...: links the same
objects again with the functions in another order (/ORDER). Never fails the job: says what went wrong."""
import os, pathlib, random, re, subprocess, sys, time
printed, made, out, name = sys.argv[1], pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]).resolve(), sys.argv[4]
def environment():
    where = subprocess.run([r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe", "-latest", "-products", "*", "-property", "installationPath"], capture_output=True, text=True).stdout.strip()
    bat = pathlib.Path(where, "VC", "Auxiliary", "Build", "vcvars64.bat"); print("vcvars", bat, bat.exists())
    said = subprocess.run(f'cmd /d /s /c ""{bat}" >nul && set"', capture_output=True, text=True, errors="replace").stdout
    return dict(l.split("=", 1) for l in said.splitlines() if "=" in l and not l.startswith("="))
def main():
    text = open(printed, encoding="utf-8", errors="replace").read()
    lines = [l for l in text.splitlines() if re.search(r"/OUT:", l, re.I)]
    print(len(text), "characters,", len(lines), "link commands"); line = max(lines, key=len)
    args = [a.replace("\\\\", "\\").replace('\\"', '"') for a in re.findall(r'"((?:[^"\\]|\\.)*)"', line)]
    at = next(i for i, a in enumerate(args) if a.lower().endswith("link.exe")); args = args[at:]
    drop = re.compile(r"/(OUT|PDB|MAP|ORDER|NATVIS|IMPLIB):", re.I)
    rest = [a for a in args[1:] if not drop.match(a)]
    print("linker", args[0], len(rest), "arguments", [a for a in rest if re.match(r"/(OPT|DEBUG|ENTRY|SUBSYSTEM)", a, re.I)])
    env = {**os.environ, **environment()}; work = pathlib.Path("relink"); work.mkdir(exist_ok=True)
    def link(to, more):
        rsp = work / "args.rsp"
        rsp.write_text("\n".join('"' + a + '"' for a in [*rest, f"/OUT:{to}", f"/PDB:{work.resolve() / 'x.pdb'}", *more]), encoding="utf-16")
        began = time.time(); p = subprocess.run([args[0], f"@{rsp}"], capture_output=True, text=True, errors="replace", env=env)
        print(f"{to.name}: {p.returncode} in {time.time() - began:.0f} s, {to.stat().st_size if to.exists() else 0} bytes", (p.stdout + p.stderr)[-600:] if p.returncode else "", flush=True)
        return p.returncode == 0
    plain = work.resolve() / "plain.exe"; mapped = work.resolve() / "plain.map"
    if not link(plain, [f"/MAP:{mapped}"]): return
    print("the same size as cargo's:", plain.stat().st_size == made.stat().st_size, plain.stat().st_size, made.stat().st_size)
    names = []
    for l in open(mapped, encoding="utf-8", errors="replace"):
        m = re.match(r"^ 0001:[0-9a-f]{8}\s+(\S+)\s+[0-9a-f]{16} f ", l)
        if m: names.append(m[1])
    print(len(names), "functions")
    for seed in sys.argv[5:]:
        mixed = sorted(set(names)); random.Random(int(seed)).shuffle(mixed)
        order = work / f"order{seed}.txt"; order.write_text("\n".join(mixed) + "\n", encoding="ascii", errors="ignore")
        to = out / f"{name}{seed}" / f"{name}{seed}.exe"; to.parent.mkdir(parents=True, exist_ok=True)
        link(to, [f"/ORDER:@{order.resolve()}"])
try: main()
except Exception as e: print("NOT linked again:", type(e).__name__, e)
