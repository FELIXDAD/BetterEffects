# The resident test plug-in in a real BAE with real keys: drive.py <bae> <folder with the plug-in>
import ctypes, os, pathlib, subprocess, sys, tempfile, time
bae, plugs = sys.argv[1:3]
win = os.name == 'nt'
work = pathlib.Path(tempfile.mkdtemp()); log = work / 'log.txt'
env = dict(os.environ, BAE_HOME=str(work / 'home'), BAE_AEX_ONLY_PLUGIN_PATH='1', BAE_AEX_PLUGIN_PATH=plugs, BAE_TEST_STAYS=str(log))
def lines(): return log.read_text().splitlines() if log.exists() else []
def until(what, done, s=60):
    end = time.time() + s
    while time.time() < end:
        r = done()
        if r: return r
        time.sleep(.05)
    print('NOT:', what); print('\n'.join([l for l in lines() if l != 'idle'][-20:])); print('front:', front()); shot(); finish(1)
def finish(code):
    for p in (p1,):
        if p and p.poll() is None: p.kill()
    for f in work.rglob('*.log'):
        print('== log', f.name); print('\n'.join(l for l in f.read_text(errors='replace').splitlines() if 'plug-in' in l.lower() or 'aex' in l.lower())[-6000:])
    sys.exit(code)
def shot():
    try:
        if not win: subprocess.run(['screencapture', '-x', '-t', 'jpg', str(work / 's.jpg')]); print('screenshot', (work / 's.jpg').exists())
    except Exception as e: print(e)
if win:
    u = ctypes.windll.user32
    class KI(ctypes.Structure): _fields_ = [('vk', ctypes.c_ushort), ('scan', ctypes.c_ushort), ('flags', ctypes.c_ulong), ('time', ctypes.c_ulong), ('extra', ctypes.c_void_p)]
    class IN(ctypes.Structure): _fields_ = [('type', ctypes.c_ulong), ('ki', KI), ('pad', ctypes.c_ubyte * 8)]
    CODES = {'ctrl': 0x11, 'space': 0x20, 'return': 0x0d, 'cmd': 0x11}
    def key(k, up):
        v = CODES.get(k, ord(k.upper()[0])); i = IN(1, KI(v, u.MapVirtualKeyW(v, 0), 2 if up else 0, 0, None)); u.SendInput(1, ctypes.byref(i), ctypes.sizeof(IN))
    def front():
        h = u.GetForegroundWindow(); p = ctypes.c_ulong(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); return p.value
else:
    here = pathlib.Path(__file__).parent; press = work / 'press'
    subprocess.run(['clang', '-framework', 'ApplicationServices', '-framework', 'AppKit', '-o', str(press), str(here / 'press.m')], check=True)
    CODES = {'ctrl': 59, 'space': 49, 'return': 36, 'cmd': 55, 'g': 5, 'l': 37, 'o': 31, 'w': 13, 'z': 6, 'n': 45, 'alt': 58}
    flags = {'cmd': 0x100000, 'ctrl': 0x40000, 'alt': 0x80000}; held = []
    def key(k, up):
        if k in flags: (held.remove if up else held.append)(k)
        subprocess.run([str(press), str(CODES[k]), str(int(not up)), str(sum(flags[h] for h in held))])
    def front(): return int(subprocess.run([str(press)], capture_output=True, text=True).stdout or 0)
def tap(k): key(k, False); time.sleep(.05); key(k, True); time.sleep(.05)
def chord(m, k, hold=.15): key(m, False); key(k, False); time.sleep(hold); key(k, True); key(m, True)
asked = [0]
def script(source):
    asked[0] += 1; new = work / 'log.new'; new.write_text('script ' + source); os.replace(new, work / 'log.do')
    n = asked[0]; return until('script', lambda: (r := [l for l in lines() if l.startswith('script ')]) and len(r) >= n and r[n - 1])
def kids(p):
    if win: out = subprocess.run(['powershell', '-NoProfile', '-c', f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={p}' | % {{ $_.Name + ' ' + $_.ProcessId }}"], capture_output=True, text=True).stdout
    else: out = subprocess.run(['ps', '-axo', 'pid,ppid,command'], capture_output=True, text=True).stdout; out = '\n'.join(l for l in out.splitlines() if len(l.split()) > 1 and l.split()[1] == str(p))
    return [l.strip() for l in out.splitlines() if 'bae-aex-runner' in l]
def cpu(p):
    if win:
        h = ctypes.windll.kernel32.OpenProcess(0x1000, 0, p); t = [ctypes.c_ulonglong() for _ in range(4)]; ctypes.windll.kernel32.GetProcessTimes(h, *map(ctypes.byref, t)); ctypes.windll.kernel32.CloseHandle(h); return (t[2].value + t[3].value) / 1e7
    t = subprocess.run(['ps', '-o', 'cputime=', '-p', str(p)], capture_output=True, text=True).stdout.strip().split(':'); return sum(float(x) * 60 ** i for i, x in enumerate(reversed(t)))
p1 = subprocess.Popen([bae], env=env, stdout=open(work / 'out.log', 'w'), stderr=subprocess.STDOUT)
until('the plug-in is called: BAE is in front', lambda: lines().count('idle') > 10, 180); print('ok   started, called while BAE is in front')
run = kids(p1.pid); print('     processes:', run)
if win:  # The first page takes the keys while it is there: a new project, as a person clicks it.
    r = (ctypes.c_long * 4)(); u.GetWindowRect(u.GetForegroundWindow(), r); u.SetCursorPos(int(r[0] + (r[2] - r[0]) * .0444), int(r[1] + (r[3] - r[1]) * .165)); time.sleep(.2)
    for f in (2, 4): u.mouse_event(f, 0, 0, 0, 0); time.sleep(.1)
    time.sleep(2)
else:  # The same with the keys of its menu: File > New Project.
    key('cmd', False); key('alt', False); tap('n'); key('alt', True); key('cmd', True); time.sleep(3)
print('    ', script("app.project.items.addComp('C', 640, 360, 1, 10, 25); var c = app.project.item(1); c.layers.addSolid([1, 0, 0], 'S', 640, 360, 1); c.openInViewer(); c.layer(1).selected = true; c.selectedLayers.length"))
time.sleep(2)
layers = "app.project.item(1).numLayers + ''"
print('     before:', script("app.project.item(1).layers.addSolid([0, 1, 0], 'T', 640, 360, 1); app.project.item(1).numLayers + ''"), 'front', front() == p1.pid); chord('cmd', 'z', .15); time.sleep(4); left = script(layers); print('     layers after an undo with the keyboard, no other window yet:', left)
if left != 'script 0 1': print('NOT: the keyboard reaches BAE'); shot(); finish(1)
if win:
    h = u.GetForegroundWindow(); k = u.GetWindowThreadProcessId(h, None)
    class GTI(ctypes.Structure): _fields_ = [('size', ctypes.c_ulong), ('flags', ctypes.c_ulong), ('active', ctypes.c_void_p), ('focus', ctypes.c_void_p), ('rest', ctypes.c_void_p * 4), ('caret', ctypes.c_long * 4)]
    def focus():
        g = GTI(); g.size = ctypes.sizeof(GTI); u.GetGUIThreadInfo(u.GetWindowThreadProcessId(u.GetForegroundWindow(), None), ctypes.byref(g)); return hex(g.active or 0), hex(g.focus or 0)
    print('     active and focused window', focus())
pid = int([w for w in run[0].split() if w.isdigit()][0]); a, b, t = cpu(pid), cpu(p1.pid), time.time(); time.sleep(20); s = time.time() - t
print(f'     BAE in front and still, {s:.0f} s: the plug-in {100 * (cpu(pid) - a) / s:.2f} % of a core, BAE {100 * (cpu(p1.pid) - b) / s:.2f} %')
chord('ctrl', 'space'); until('its window', lambda: 'window' in lines()); print('ok   Ctrl+Space opened its window')
until('its window in front', lambda: front() == pid, 10); print('ok   it is in front')
for k in 'glow': tap(k)
tap('return'); until('typed', lambda: 'closed' in lines()); print('ok  ', [l for l in lines() if l.startswith(('key', 'applied', 'nothing'))])
until('BAE in front again', lambda: front() == p1.pid, 10); print('ok   BAE is in front again')
effects = "var g = app.project.item(1).layer(1).property('ADBE Effect Parade'), o = []; for (var i = 1; i <= g.numProperties; i++) o.push(g.property(i).matchName); '[' + o.join() + ']'"
put = script(effects); print('     effects:', put, focus() if win else '')
if put != 'script 0 [ADBE Glo2]': print('NOT: the effect is on the layer'); finish(1)
for n in range(3):
    chord('cmd', 'z', .15); t = time.time(); after = ''
    while time.time() - t < 8 and after != 'script 0 []': time.sleep(.5); after = script(effects)
    print(f'     undo {n + 1}: {after} after {time.time() - t:.1f} s, front {front() == p1.pid}')
    if after == 'script 0 []': break
if after != 'script 0 []': print('NOT: undone'); finish(1)
print('ok   undone with the keyboard')
p1.terminate(); until('its process ends', lambda: not any(str(pid) == l.split()[0] for l in subprocess.run(['ps', '-axo', 'pid'], capture_output=True, text=True).stdout.splitlines() if l.split()) if not win else not cpu(pid), 15); print('ok   it ended with BAE')
finish(0)
