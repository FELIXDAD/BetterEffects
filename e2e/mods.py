"""Keys with Ctrl and Shift in a real BAE with real keys (Windows, a machine nobody uses): is one lost beside a plug-in that stays?
    mods.py <bae.exe> <folder of the test plug-in, or an empty one> <out> <undos> <each of the others>"""
import ctypes as C, json, os, subprocess, sys, time
from ctypes import wintypes as W
exe, plugs, out = map(os.path.abspath, sys.argv[1:4]); UNDOS, EACH = int(sys.argv[4]), int(sys.argv[5]); os.makedirs(out, exist_ok=True); slog = os.path.join(out, 'stays.txt')
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'tools', 'windows'))
os.environ.update(BAE_AEX_ONLY_PLUGIN_PATH='1', BAE_AEX_PLUGIN_PATH=plugs, BAE_TEST_STAYS=slog)
import bae_window as B
U = B.U; U.GetForegroundWindow.restype = W.HWND; t0 = time.time(); LEFT, RIGHT, HOME = 0x25, 0x27, 0x24
def say(*a): print(f'{time.time() - t0:6.1f}', *a, flush=True)
def owner(w): p = W.DWORD(); U.GetWindowThreadProcessId(w, C.byref(p)); return p.value
def front(): w = U.GetForegroundWindow(); return owner(w) if w else 0
def lines(): 
    try: return open(slog, encoding='utf-8', errors='replace').read().splitlines()
    except OSError: return []
def count(w): return lines().count(w)
def key(vk, up): e = B.Input(1, B.Key(vk, U.MapVirtualKeyW(vk, 0), (2 if up else 0) | (1 if vk in (LEFT, RIGHT, HOME) else 0), 0, 0)); U.SendInput(1, C.byref(e), C.sizeof(e))
def press(*vk, hold=.03):
    for v in vk: key(v, False); time.sleep(.015)
    time.sleep(hold)
    for v in vk[::-1]: key(v, True); time.sleep(.01)
def until(f, s):
    e = time.time() + s
    while time.time() < e:
        r = f()
        if r: return r
        time.sleep(.01)
def ev(s):
    o = json.loads(bae.tool('script_run', source=s)); o = o.get('output', o)
    if o.get('error'): raise RuntimeError(o['error'])
    return o.get('result')
bae = B.Bae(exe, out, settings={'memory_cpu.preview_cache_mib': 1024}); B.until(bae.endpoint, 90, 'endpoint'); bae.prepared(150); bae.front(); B.click(*bae.at_points(B.HOME_NEW_PROJECT)); time.sleep(3)
ev("var c = app.project.items.addComp('A', 640, 360, 1, 10, 25); c.layers.addSolid([1,0,0],'S',640,360,1); c.openInViewer(); c.layer(1).selected = true; 1"); time.sleep(3)
there = any(f for f in os.listdir(plugs)); 
if there: assert until(lambda: count('idle') > 10, 60), 'the plug-in is not called'
say('plug-in there:', there, '| BAE in front:', front() == bae.process.pid); bae.shot('start')
fx = lambda: int(float(ev("app.project.activeItem.layer(1).property('ADBE Effect Parade').numProperties"))); pick = lambda: ev("app.project.activeItem.layer(1).selected = true; 1")
result = {}
def tally(what, lost, n, notes): result[what] = (lost, n); say(f'{what}: {lost} of {n} lost', notes[:6])
def undos():
    lost, notes, other = 0, [], 0
    for n in range(UNDOS):
        pick(); opened, shut = count('window'), count('closed'); press(B.CTRL, 0x20, hold=.08)
        if not until(lambda: count('window') > opened and front() != bae.process.pid, 3): other += 1; notes.append(f'{n}: its window did not open'); bae.front(); continue
        time.sleep(.05)
        for c in 'GLOW': press(ord(c), hold=.01)
        press(B.ENTER, hold=.01)
        if not until(lambda: count('closed') > shut and front() == bae.process.pid, 4) or not until(lambda: fx() == 1, 3): other += 1; notes.append(f'{n}: no effect was put on'); bae.front(); ev("var g = app.project.activeItem.layer(1).property('ADBE Effect Parade'); while (g.numProperties) g.property(1).remove(); 1"); continue
        press(B.CTRL, ord('Z'))
        if not until(lambda: fx() == 0, 4):
            press(B.CTRL, ord('Z')); again = until(lambda: fx() == 0, 3); lost += 1; notes.append(f'{n}: not taken back in 4 s, a second time: {bool(again)}')
            if not again: ev("app.project.activeItem.layer(1).property('ADBE Effect Parade').property(1).remove(); 1")
    if other: say('other trouble:', other, notes[:6])
    tally('an effect, then Ctrl+Z', lost, UNDOS - other, notes)
def copies():
    # Two layers in turn: Ctrl+C on one, Ctrl+V. A lost C pastes the other one, a lost V nothing. (BAE keeps layers for itself: the system's clipboard does not tell.)
    lost, notes = 0, []; ev("var c = app.project.activeItem; c.layer(1).name = 'ONE'; var t = c.layers.addSolid([0,1,0],'TWO',640,360,1); 1"); names = lambda: str(ev("var c = app.project.activeItem, o = []; for (var i = 1; i <= c.numLayers; i++) o.push(c.layer(i).name); o.join('|')")).split('|')
    for n in range(EACH):
        want, was = ('ONE', 'TWO')[n % 2], names(); ev(f"var c = app.project.activeItem; for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = c.layer(i).name == '{want}'; 1"); time.sleep(.05)
        press(B.CTRL, ord('C')); time.sleep(.08); press(B.CTRL, ord('V')); until(lambda: len(names()) != len(was), 2); now = names(); more = [x for x in set(now) if now.count(x) > was.count(x)]
        if len(now) == len(was): lost += 1; notes.append(f'{n}: nothing was pasted')
        elif not (more and more[0].startswith(want)): lost += 1; notes.append(f'{n}: {want} was copied, {more} pasted')
        ev(f"var c = app.project.activeItem, seen = {{}}; for (var i = c.numLayers; i >= 1; i--) {{ var l = c.layer(i), k = l.name.substr(0, 3); if (seen[k]) l.remove(); else {{ seen[k] = 1; l.name = k; }} }} 1")
    tally('Ctrl+C, Ctrl+V', lost, EACH, notes)
def arrows():
    lost, notes = 0, []; pick(); at = lambda: round(float(ev('app.project.activeItem.time')) * 25); place = "app.project.activeItem.layer(1).property('ADBE Transform Group').property('ADBE Position').value.join()"
    for n in range(EACH):
        way = RIGHT if n % 2 == 0 else LEFT; was, p = at(), ev(place); press(B.CTRL, B.SHIFT, way); want = was + (10 if way == RIGHT else -10); got = until(lambda: at() != was and at() + 1000, 2) or was + 1000
        if at() != want or ev(place) != p: lost += 1; notes.append(f'{n}: {was} > {at()}, moved {ev(place) != p}'); ev(f'app.project.activeItem.time = {want / 25}; 1')
    tally('Ctrl+Shift+arrow (ten frames)', lost, EACH, notes)
def drags():
    lost, notes = 0, []; place = lambda: [float(v) for v in str(ev("app.project.activeItem.layer(1).property('ADBE Transform Group').property('ADBE Position').value.join()")).split(',')[:2]]; x, y = bae.at((.5, .35))
    for n in range(EACH):
        ev("app.project.activeItem.layer(1).property('ADBE Transform Group').property('ADBE Position').setValue([320, 180]); app.project.activeItem.layer(1).selected = true; 1"); time.sleep(.05)
        U.SetCursorPos(int(x), int(y)); time.sleep(.08); U.mouse_event(2, 0, 0, 0, 0); time.sleep(.05); key(B.SHIFT, False); time.sleep(.03)
        for i in range(1, 9): U.SetCursorPos(int(x) + i * 9, int(y) + i * 4); time.sleep(.02)
        time.sleep(.06); U.mouse_event(4, 0, 0, 0, 0); time.sleep(.03); key(B.SHIFT, True); until(lambda: place()[0] != 320, 1.5); p = place()
        if p[0] == 320 or abs(p[1] - 180) > .01: lost += 1; notes.append(f'{n}: at {p}')
    tally('dragged with Shift (stays on one line)', lost, EACH, notes); bae.shot('drags')
only = sys.argv[6].split(',') if len(sys.argv) > 6 else None
for part in (undos if there else None, copies, arrows, drags):
    if part and only and part.__name__ not in only: continue
    if part:
        try: part()
        except Exception as x: say('TROUBLE in', part.__name__, repr(x)[:300]); result[part.__name__] = 'trouble'
say('RESULT', json.dumps(result)); bae.process.kill()
