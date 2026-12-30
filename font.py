#!/usr/bin/env python3
"""font.py NAME=program NAME=program project.bae comp out_folder: one frame of a comp by each version; how many pixels are lit, and the picture in letters, so nothing has to be copied to see whether there is text."""
import os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); from scenes import pixels
def main():
    two = [a.split("=", 1) for a in sys.argv[1:3]]; project, comp, out = sys.argv[3:6]
    for v, exe in two:
        folder = os.path.join(os.path.abspath(out), v); os.makedirs(folder, exist_ok=True); home = folder + "-home"
        r = subprocess.run([exe, "--safe-mode", "render", project, "-c", comp, "--frame", "0", "-o", os.path.join(folder, "f.png"), "--json"], capture_output=True, text=True, encoding="utf-8", errors="replace", env={**os.environ, "BAE_HOME": home}, timeout=60)
        made = sorted(f for f in os.listdir(folder) if f.endswith(".png"))
        if not made: print(f"{v}: NO PICTURE, exit {r.returncode}: {r.stderr[-300:]}"); continue
        w, h, kind, bits, data = pixels(open(os.path.join(folder, made[0]), "rb").read()); n = {0: 1, 2: 3, 4: 2, 6: 4}[kind]; step = bits // 8; c = min(3, n)
        light = lambda x, y: max(data[(y * w + x) * n * step + k * step] for k in range(c)) * (data[(y * w + x) * n * step + 3 * step] if kind == 6 else 255) // 255
        base = light(0, 0); lit = sum(abs(light(x, y) - base) > 40 for y in range(0, h, 2) for x in range(0, w, 2)); print(f"{v}: {w} x {h}, {lit} of {(w // 2) * (h // 2)} points differ from the ground")
        import json
        try: said = json.loads(r.stdout[r.stdout.index("{"):]); print("   undrawn_text:", json.dumps(said.get("undrawn_text", "(it says nothing of it)"), ensure_ascii=False)[:300])
        except ValueError: print("   it said:", r.stdout[-200:])
        # Line by line: from which row to which there is something, how wide, how many points.
        rows = [[x for x in range(0, w, 2) if abs(light(x, y) - base) > 40] for y in range(h)]; y = 0; count = 0
        while y < h:
            if not rows[y]: y += 1; continue
            y0 = y
            while y < h and any(rows[y:y + 6]): y += 1
            xs = [x for q in rows[y0:y] for x in q]; count += 1; print(f"   line {count}: rows {y0} to {y}, columns {min(xs)} to {max(xs)}, {len(xs)} points")
        W, H = 110, 30
        for Y in range(H):
            row = ""
            for X in range(W):
                x0, y0 = X * w // W, Y * h // H
                most = max(abs(light(min(w - 1, x0 + d), min(h - 1, y0 + e)) - base) for d in range(0, w // W + 1, 4) for e in range(0, h // H + 1, 4))
                row += " .:*#"[min(4, most // 52)]
            print("|" + row + "|")
main()
