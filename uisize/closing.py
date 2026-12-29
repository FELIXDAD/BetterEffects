"""closing.py <repo> <bae.exe> <out>: an extension's floating panel in BAE's window (one screen): made larger, closed by its button (is anything white seen?), opened again, and again after a restart: where and as large as it was."""
import json, os, shutil, sys, threading, time
REPO, EXE, OUT = map(os.path.abspath, sys.argv[1:4]); os.makedirs(OUT, exist_ok=True); sys.path.insert(0, os.path.join(REPO, "tools", "windows"))
import covered_panel as cover  # noqa: E402
from bae_window import U, W, Bae, Results, until  # noqa: E402
import extension_pages  # noqa: E402
from extension_pages import FIELD, make  # noqa: E402
from panel_checks import unsigned  # noqa: E402
from press_keys import press  # noqa: E402
from use_mouse import Mouse  # noqa: E402
from PIL import ImageGrab  # noqa: E402
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
home = os.path.join(OUT, "home"); shutil.rmtree(home, ignore_errors=True); os.makedirs(os.path.join(home, "config")); cover.COLORS = {"green": (0, 255, 0)}; make(home, cover.COLORS, FIELD.replace(getattr(extension_pages, "RESIZE", "-"), ""), 900)  # (its manifest says 900 x 900)
json.dump({"kind": "bae-preferences", "version": 1, "data": {"appearance.language": "en", "startup_repair.enable_home_screen": False}}, open(os.path.join(home, "config", "preferences.json"), "w"))
R, before = Results(), unsigned("1")
def page():
    box, n = cover.Screen().of("green"); return box if box and n > 1000 else None
def start():
    bae = Bae(EXE, OUT, home=home); until(bae.endpoint, 60, "endpoint"); bae.prepared(); bae.front(); m = Mouse(bae, ""); m.settle(); return bae, m
def show(m):
    m.menu("Window", "Extensions", "Cover green"); until(page, 60, None); time.sleep(2); m.settle(); return page()
def alike(a, b, by=2): return bool(a) and bool(b) and all(abs(p - q) <= by for p, q in zip(a, b))
try:
    bae, m = start(); first = show(m); print("first:", first, flush=True); bae.shot("first"); s = bae.scale(); R.add(alike((first[2] - first[0], first[3] - first[1]), (636 * s, 453 * s), 3), f"the first time the page is {first[2] - first[0]} x {first[3] - first[1]}, as in AE 636 x 453")
    m.hand.drag((first[2] + 1, first[3] + 1), (first[2] + 121, first[3] + 81), hold=0.5); m.settle(); large = page(); bae.shot("larger")
    R.add(alike((large[2] - large[0], large[3] - large[1]), (first[2] - first[0] + 120, first[3] - first[1] + 80), 6), f"dragged at its corner by 120, 80: {first} -> {large}")
    m.hand.drag(((large[0] + large[2]) / 2, large[1] - 36 * bae.scale()), ((large[0] + large[2]) / 2 + 90, large[1] - 36 * bae.scale() + 50), hold=0.5); m.settle(); large = page(); print("moved to", large, flush=True)
    button = lambda b: [n for n in m.panels.read() if n[0].endswith("Close") and b[1] - 62 * bae.scale() < n[2] < b[1] - 26 * bae.scale() and n[1] > b[0] and n[3] < b[2] + 8]; close = button(large) or print([n for n in m.panels.read() if "Close" in n[0]]); print("close buttons:", close, flush=True)
    seen, on = [], [True]
    def watch():
        while on[0]:
            p = ImageGrab.grab(large).convert("RGB"); w = p.resize((40, 40)).getdata(); seen.append((time.time(), sum(1 for c in w if min(c) >= 245) / 1600, sum(1 for c in w if c == (0, 255, 0)) / 1600, p))
    t = threading.Thread(target=watch); t.start(); time.sleep(0.4); n = close[-1]; m.hand.click(((n[1] + n[3]) / 2, (n[2] + n[4]) / 2)); time.sleep(4); on[0] = False; t.join()
    field = max(w for _, w, g, _ in seen[:3]); white = [(round(a - seen[0][0], 2), round(w, 2)) for a, w, g, _ in seen if w > field + 0.2]
    for i, s in enumerate([s for s in seen if s[1] > field + 0.2][:3]): s[3].save(os.path.join(OUT, f"white_{i}.png"))
    R.add(not white and not page(), f"closed by its button: {len(seen)} pictures in 4 s, {len(white)} of them white {white[:5]}")
    again = show(m); bae.shot("again"); R.add(alike(again, large), f"opened again: {again}, was {large}")
    n = button(again)[-1]; m.hand.click(((n[1] + n[3]) / 2, (n[2] + n[4]) / 2)); m.settle()
    U.PostMessageW(W.HWND(bae.window), 0x10, 0, None)
    for _ in range(30):
        if bae.process.poll() is not None: break
        time.sleep(0.5); d = [n for n in m.panels.read() if n[0] in ("Don't Save", "Don’t Save")] if bae.process.poll() is None else []
        if d: m.hand.click(((d[0][1] + d[0][3]) / 2, (d[0][2] + d[0][4]) / 2))
    R.add(bae.process.poll() is not None, "BAE quits"); bae.process.kill(); bae, m = start(); third = show(m); bae.shot("after a restart"); R.add(alike(third, large), f"after a restart: {third}, was {large}")
finally: unsigned(before)
R.end(bae)
