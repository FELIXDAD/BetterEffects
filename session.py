"""A Windows machine that stays: runs each new step.py of the branch in one and the same Python, with BAE open."""
import contextlib, glob, io, os, shutil, subprocess, sys, time, traceback
sys.path.insert(0, os.path.join(os.getcwd(), "tools", "windows"))
BR = sys.argv[1]; end = time.time() + float(sys.argv[2]) * 60
URL = f"https://x-access-token:{os.environ['GH_TOKEN']}@github.com/{os.environ['GITHUB_REPOSITORY']}"
G = {"__name__": "walk", "EXE": glob.glob("program/**/bae.exe", recursive=True)[0]}
os.makedirs("shots", exist_ok=True)
def git(*a, cwd=None): return subprocess.run(["git", *a], cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace")
shutil.rmtree("../in", ignore_errors=True); os.makedirs("../in"); git("init", "-q", ".", cwd="../in")
class Tee(io.StringIO):
    def write(self, s): sys.__stdout__.write(s); sys.__stdout__.flush(); return super().write(s)
def tell(said):
    d = "../r"; shutil.rmtree(d, ignore_errors=True)
    if os.path.exists(d): d = "../r%d" % time.time()
    os.makedirs(d); open(d + "/said.txt", "w", encoding="utf-8").write(said)
    for f in glob.glob("shots/*"): shutil.move(f, d)
    git("init", "-q", ".", cwd=d); git("add", ".", cwd=d); git("-c", "user.name=ci", "-c", "user.email=ci@example.invalid", "commit", "-qm", "result", cwd=d)
    for _ in range(4):
        if git("push", "-qf", URL, f"HEAD:refs/heads/{BR}-out", cwd=d).returncode == 0: break
        time.sleep(2)
last = None; tell("ready\n")
while time.time() < end:
    r = git("ls-remote", URL, f"refs/heads/{BR}-in", cwd="../in"); at = r.stdout.split("\t")[0]
    if not at or at == last: time.sleep(4); continue
    last = at; git("fetch", "-q", "--depth", "1", URL, f"refs/heads/{BR}-in", cwd="../in"); git("checkout", "-qf", "FETCH_HEAD", cwd="../in")
    src = open("../in/step.py", encoding="utf-8").read(); out = Tee(); t = time.time()
    if src.startswith("# STOP"): break
    print("step", src[:60].splitlines()[0], flush=True)
    with contextlib.redirect_stdout(out):
        try: exec(compile(src, "step.py", "exec"), G)
        except BaseException: print(traceback.format_exc())
        print("STEP %.0f s, at %s" % (time.time() - t, src.splitlines()[0]))
    tell(out.getvalue())
try: G["bae"].process.kill()
except Exception: pass
