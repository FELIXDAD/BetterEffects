"""exit_loop.py <bae.exe> <project> <out> <minutes>: BAE is started and closed again and again, two at a time.
Where one does not end within 25 s, what each of its threads does is written down."""
import ctypes as C, glob, os, subprocess, sys, threading, time
from ctypes import wintypes as W
U = C.WinDLL("user32")
exe, project, out, minutes = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.abspath(sys.argv[3]), float(sys.argv[4])
os.makedirs(out, exist_ok=True)
CDB = next(iter(glob.glob(r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe")), None)
end, lock, took, hung = time.time() + minutes * 60, threading.Lock(), [], []

def window(pid):
    found = []
    def each(w, _):
        p, r = W.DWORD(), W.RECT()
        U.GetWindowThreadProcessId(w, C.byref(p)); U.GetWindowRect(w, C.byref(r))
        if p.value == pid and U.IsWindowVisible(w) and r.right - r.left > 500: found.append(w)
        return True
    U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0)
    return found[0] if found else None

def lane(n):
    waits, i = [2, 8, 1, 20, 4, 45, 12, 70, 0.3, 30], n * 3
    while time.time() < end:
        wait, i = waits[i % len(waits)], i + 1
        home = os.path.join(out, f"home{n}-{i}")
        log = open(os.path.join(out, f"log{n}-{i}.txt"), "wb")
        args = [exe, "--log", "info"] + ([project] if i % 3 else [])
        p = subprocess.Popen(args, stdout=log, stderr=log, env={**os.environ, "BAE_HOME": home})
        t = time.time()
        while not (w := window(p.pid)) and time.time() - t < 90 and p.poll() is None: time.sleep(0.1)
        if not w: print(f"lane {n}: no window, {p.poll()}", flush=True); p.kill(); continue
        time.sleep(wait)
        U.PostMessageW(w, 0x10, 0, 0); t = time.time()
        while p.poll() is None and time.time() - t < 25: time.sleep(0.02)
        with lock:
            if p.poll() is None:
                gone = window(p.pid) is None
                hung.append((n, i, wait)); print(f"HUNG lane {n} round {i}, closed after {wait} s, window gone: {gone}, project: {bool(i % 3)}", flush=True)
                if CDB and len(hung) <= 6:
                    for look in (1, 2):
                        said = subprocess.run([CDB, "-p", str(p.pid), "-pv", "-lines", "-y", os.path.dirname(exe), "-c", "~*kn 60; !locks; q"], capture_output=True, timeout=240).stdout
                        open(os.path.join(out, f"stacks{n}-{i}-{look}.txt"), "wb").write(said); time.sleep(2)
                p.kill()
            else: took.append(time.time() - t)
        log.close()

print("cdb:", CDB, flush=True)
lanes = [threading.Thread(target=lane, args=(n,)) for n in range(2)]
for t in lanes: t.start(); time.sleep(3)
for t in lanes: t.join()
took.sort()
print(f"RESULT {len(took)} ended (middle {took[len(took)//2]:.2f} s, longest {took[-1]:.2f} s), {len(hung)} did not: {hung}" if took else f"RESULT none ended, {hung}")
