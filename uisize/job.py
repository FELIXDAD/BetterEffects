"""job.py <phase>: the phases of the one Windows job. The checkout is the next batch (keep/morning-029); uisize/base and uisize/second name the commits it is compared with, and built after it."""
import filecmp, glob, os, shutil, subprocess, sys, time
os.environ.update(PYTHONIOENCODING="utf-8", PYTHONUTF8="1"); REPO = "https://github.com/FELIXDAD/BetterEffects.git"; EXE = os.path.abspath("../exe"); BEGAN = time.time()
def say(*a): print(f"[{time.time() - BEGAN:4.0f} s]", *a, flush=True)
def run(*a, minutes=20, **k):
    try: return subprocess.run(a, timeout=minutes * 60, **k).returncode
    except subprocess.TimeoutExpired: say("took too long:", a[1:3]); subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True); return 99
def told(name, *a, minutes=10, **k):
    """A test: what it says goes to keep/<name>/out.txt, its RESULT lines here, too."""
    os.makedirs(f"keep/{name}", exist_ok=True); began = time.time()
    with open(f"keep/{name}/out.txt", "w", encoding="utf-8") as f: code = run(sys.executable, *a, stdout=f, stderr=f, minutes=minutes, **k)
    lines = open(f"keep/{name}/out.txt", encoding="utf-8", errors="replace").read().splitlines(); subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True)
    say(f"--- {name}: {code}, {time.time() - began:.0f} s"); print("\n".join(l for l in lines if l.startswith("RESULT") or "Error" in l)[-6000:], flush=True)
def keep_tools(to):
    """The tests of this tree beside the checkout: it changes under them."""
    shutil.rmtree(to, ignore_errors=True); shutil.copytree("tools/windows", to + "/tools/windows"); shutil.copytree("../uisize", to + "/uisize", dirs_exist_ok=True); return os.path.abspath(to)
def build(to):
    if os.path.exists("target/debug/bae.exe"): os.remove("target/debug/bae.exe")
    code = run("cargo", "build", "--locked", "-q", "-p", "bae", minutes=60); say("built", to, code)
    if code: sys.exit("does not build: " + to)
    os.makedirs(f"{EXE}/{to}", exist_ok=True)
    for f in glob.glob("target/debug/*.exe"): shutil.copy(f, f"{EXE}/{to}/")
def go_to(name):
    at = open(f"../uisize/{name}").read().strip()
    if run("git", "fetch", "-q", "--depth", "1", REPO, at) or run("git", "checkout", "-q", "-f", "FETCH_HEAD"): sys.exit("no " + name)
    say(name, "is", at)
def exe(of): return f"{EXE}/{of}/bae.exe"
def second(on):
    tool = glob.glob("../idd/**/deviceinstaller64.exe", recursive=True); os.environ["IDD"] = os.path.abspath(tool[0]) if tool else ""
    if tool: run(os.environ["IDD"], "enableidd", "1" if on else "0", cwd=os.path.dirname(os.environ["IDD"])); time.sleep(6)
P = {}
def phase(f): P[f.__name__] = f; return f
@phase
def batch():
    shutil.copytree("uisize", "../uisize", dirs_exist_ok=True); build("batch"); keep_tools("../a")
@phase
def small():
    told("close", "../a/tools/windows/close_one_panel.py", exe("batch"), "keep/close"); told("covered", "../a/tools/windows/covered_panel.py", exe("batch"), "keep/covered")
@phase
def shell():
    """The main window's own tests, all of them once: what the merge group asks for (tools/ci/rerun_warp_crash.py as in ci.yml)."""
    os.makedirs("keep/shell", exist_ok=True); env = {**os.environ, "BAE_GPU_VALIDATION": "0", "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER": "python " + os.path.abspath("tools/ci/rerun_warp_crash.py").replace("\\", "/")}
    with open("keep/shell/out.txt", "w", encoding="utf-8") as f: code = run("cargo", "test", "--locked", "--no-fail-fast", "-p", "bae-shell", "--lib", stdout=f, stderr=f, minutes=70, env=env)
    lines = open("keep/shell/out.txt", encoding="utf-8", errors="replace").read().splitlines(); say("shell", code); print("\n".join(l for l in lines if l.endswith("FAILED") or l.startswith(("test result", "error", "    ")) or "panicked" in l)[-6000:], flush=True)
@phase
def few():
    """What was red in the whole run, and the layout tests: `few.txt`, a line for each run (the first word: how many threads)."""
    os.makedirs("keep/few", exist_ok=True); env = {**os.environ, "BAE_GPU_VALIDATION": "0"}
    for i, line in enumerate(open("../uisize/few.txt", encoding="utf-8").read().splitlines()):
        threads, *names = line.split()
        with open(f"keep/few/{i}.txt", "w", encoding="utf-8") as f: code = run("cargo", "test", "--locked", "--no-fail-fast", "-p", "bae-shell", "--lib", "--", "--nocapture", f"--test-threads={threads}", *names, stdout=f, stderr=f, minutes=25, env=env)
        lines = open(f"keep/few/{i}.txt", encoding="utf-8", errors="replace").read().splitlines(); say("few", names, code); print("\n".join(l[:300] for l in lines if l.startswith(("test ", "error")) or "panicked" in l or " rows" in l)[-5000:], flush=True)
@phase
def pixels():
    go_to("base"); build("before")
    if filecmp.cmp(exe("before"), exe("batch"), shallow=False): sys.exit("the same program twice")
    told("pixels", "../a/uisize/shots.py", exe("before"), exe("batch"), "keep/pixels", minutes=15, env={**os.environ, "ONLY_SAME": "1"}); print(open("keep/pixels/out.txt", encoding="utf-8").read()[-1500:])
@phase
def sizes():
    told("size", "../a/tools/windows/text_size.py", exe("batch"), "keep/size", minutes=15); told("pictures", os.path.abspath("../a/uisize/window_sizes.py"), exe("batch"), "keep/pictures", minutes=12, cwd=None, env={**os.environ, "PYTHONPATH": os.path.abspath("../a/tools/windows")})
@phase
def floating():
    go_to("second"); build("second"); b = keep_tools("../b"); told("closing", b + "/uisize/closing.py", b, exe("second"), "keep/closing"); told("covered2", b + "/tools/windows/covered_panel.py", exe("second"), "keep/covered2")
@phase
def walk():
    if run(sys.executable, "../b/uisize/second_screen.py", "../idd", minutes=8): sys.exit("no second screen")
    second(True); b = os.path.abspath("../b"); told("walk", b + "/uisize/walk.py", b, exe("second"), "keep/walk", "100", "150", "out_and_back,together,sizes,again,work,effect_controls,project_panel,extension,script_panel,front_and_back,flashes,switched_off", minutes=55)
@phase
def turned():
    second(True); b = os.path.abspath("../b"); told("turned", b + "/uisize/walk.py", b, exe("second"), "keep/turned", "150", "100", "out_and_back,sizes", minutes=12)
    told("large", b + "/uisize/walk.py", b, exe("second"), "keep/large", "100", "150", "out_and_back,sizes", minutes=12, env={**os.environ, "TEXT": "large"}); told("two", b + "/tools/windows/two_screens.py", exe("second"), "keep/two", minutes=10)
P[sys.argv[1]]()
