# FX Console in a real BAE with real keys (Windows): fxc.py <bae.exe> <folder with FXConsole.aex, or an empty one> <out>
# Presses keys only while BAE or its plug-in's process is in front, and stops otherwise. Ends only what it started.
import ctypes as C, json, os, subprocess, sys, time
from ctypes import wintypes as W
exe, plugs, out = [os.path.abspath(p) for p in sys.argv[1:4]]
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1', BAE_AEX_PLUGIN_PATH=plugs)
import bae_window as B
U, K = B.U, B.K; os.makedirs(out, exist_ok=True); bae = None; began = time.time()
I = C.WinDLL('imm32'); I.ImmGetDefaultIMEWnd.restype = W.HWND; I.ImmGetDefaultIMEWnd.argtypes = [W.HWND]; U.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]; U.SendMessageW.restype = C.c_ssize_t; U.GetForegroundWindow.restype = W.HWND
def say(*a): print(f'{time.time() - began:5.1f}', *a, flush=True)
def owner(w): p = W.DWORD(); U.GetWindowThreadProcessId(w, C.byref(p)); return p.value
def kids(): return [int(l.split()[-1]) for l in subprocess.run(['powershell', '-NoProfile', '-c', f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={bae.process.pid}' | % {{ $_.Name + ' ' + $_.ProcessId }}"], capture_output=True, text=True).stdout.splitlines() if 'bae-aex-runner' in l]
def cpu(p):
    K.OpenProcess.restype = W.HANDLE; h = K.OpenProcess(0x1000, 0, p); t = [C.c_ulonglong() for _ in range(4)]; K.GetProcessTimes(W.HANDLE(h), *map(C.byref, t)); K.CloseHandle(W.HANDLE(h)); return (t[2].value + t[3].value) / 1e7
def end(code): say('end', code); bae and bae.process.poll() is None and bae.process.kill(); sys.exit(code)
def front(): w = U.GetForegroundWindow(); return owner(w) if w else 0
def ours():
    if front() not in [bae.process.pid] + run: say('STOP: somebody else is in front', front()); end(3)
def key(*vk, hold=.05):
    ours()
    for v in vk: B.key(v); time.sleep(.03)
    time.sleep(hold)
    for v in vk[::-1]: B.key(v, True); time.sleep(.03)
def until(what, f, s=15):
    e = time.time() + s
    while time.time() < e:
        r = f()
        if r: return r
        time.sleep(.05)
    say('NOT', what); return None
def ime(): w = I.ImmGetDefaultIMEWnd(U.GetForegroundWindow()); return 'open %d, mode %d' % (U.SendMessageW(w, 0x283, 5, 0), U.SendMessageW(w, 0x283, 1, 0)) if w else 'none'
def script(s): return bae.tool('script_run', source=s)
def result(s):
    t = script(s)
    try: j = json.loads(t); return str(j.get('result', j))
    except ValueError: return t[:300]
EFFECTS = "var g = app.project.item(1).layer(1).property('ADBE Effect Parade'), o = []; for (var i = 1; i <= g.numProperties; i++) o.push(g.property(i).matchName); o.join()"
run = []
bae = B.Bae(exe, out); B.until(bae.endpoint, 90, 'endpoint'); bae.prepared(90); bae.front(); ours()
say('comp:', result("app.newProject(); var c = app.project.items.addComp('C', 640, 360, 1, 10, 25); c.layers.addSolid([1, 0, 0], 'S', 640, 360, 1); c.openInViewer(); c.layer(1).selected = true; c.selectedLayers.length"))
time.sleep(3); run = kids(); say('plug-in processes:', run)
own = [cpu(p) for p in run]; b = cpu(bae.process.pid); t = time.time(); time.sleep(20); s = time.time() - t; ours()
say(f'standing still {s:.0f} s: the plug-in', [f'{100 * (cpu(p) - a) / s:.2f} %' for p, a in zip(run, own)], f'BAE {100 * (cpu(bae.process.pid) - b) / s:.2f} % of a core')
if not run: end(0)
good = 0
if '--chinese' in sys.argv: say('chinese keyboard:', B.use_chinese(bae.window))
for turn in range(2):
    say(f'-- turn {turn + 1}; IME in BAE:', ime(), 'keyboard %x' % ((U.GetKeyboardLayout(U.GetWindowThreadProcessId(bae.window, None)) or 0) & 0xffff))
    key(B.CTRL, 0x20, hold=.15)
    if not until('the plug-in in front', lambda: front() in run, 6): bae.shot(f'{turn}_none'); end(2)
    time.sleep(.6); w = U.GetForegroundWindow(); r = W.RECT(); U.GetWindowRect(w, C.byref(r)); n = C.create_unicode_buffer(99); U.GetClassNameW(w, n, 99); say('its window', n.value, (r.left, r.top, r.right, r.bottom), 'IME there:', ime())
    for c in 'GLOW': key(ord(c))
    time.sleep(.8); bae.shot(f'{turn}_typed'); say('typed; IME:', ime())
    key(B.ENTER)
    if front() in run: time.sleep(.5)
    if front() in run: say('still open after Return: once more'); key(B.ENTER)
    if not until('BAE in front again', lambda: front() == bae.process.pid, 6):
        key(B.ESC); until('BAE in front again', lambda: front() == bae.process.pid, 6) or bae.front()
    time.sleep(.8); e = result(EFFECTS); say('effects:', e)
    if e: good += 1; key(B.CTRL, ord('Z')); time.sleep(1); say('after Ctrl+Z:', repr(result(EFFECTS)))
    # The other state of the IME for the second turn, as a person does it.
    if turn == 0: key(B.SHIFT); time.sleep(.5); say('Shift: IME', ime())
say('put on in', good, 'of 2 turns'); end(0 if good == 2 else 1)
