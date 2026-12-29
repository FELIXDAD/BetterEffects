"""loops.py [save]: truth values gathered in a loop (`busy |= ..`), in BAE's real shaders: what the graphics card makes of them against the same worked out by the processor.
Object Matte's `rouse`, `part`, `alone`, `fringe`, `differ`; the puppet; the cards; and a table of spellings. `save`: this computer's picture of the cards is what others are compared with."""
import os, sys, struct, time, itertools, numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "roto"))
import cut; from cut import *; from cut import dev
import wgpu
HERE = os.path.dirname(os.path.abspath(__file__)); START = time.time(); wrong = []
print("adapter:", {k: v for k, v in cut.adapter.info.items() if k in ("device", "backend_type", "adapter_type")}, "wgpu", wgpu.__version__)
def say(name, got, want):
    n = int((got != want).sum()); n and wrong.append(name)
    print("  %-62s %s" % (name, "right (%d of %d true)" % (want.sum(), want.size) if n == 0 else "WRONG in %d of %d; true %d, should be %d" % (n, want.size, got.sum(), want.sum()))); sys.stdout.flush()
def rd(b, t): return np.frombuffer(dev.queue.read_buffer(b), dtype=t)

# ---- 1. Object Matte ----
OLD = {
  "differ": ("""    var others = 0u;
    for (var k = 0; k < 9; k++) {
        others += select(0u, 1u, changed(held(p + vec2i(k % 3, k / 3) - 1)));
    }""", """    var whole = true;
    for (var k = 0; k < 9; k++) { whole &= changed(held(p + vec2i(k % 3, k / 3) - 1)); }
    let others = select(0u, 9u, whole);"""),
}
NEW = {
  "rouse": [("var busy = abs(side) < 2.99;", "var busy = select(0u, 1u, abs(side) < 2.99);"), ("j <= 8 && !busy;", "j <= 8 && busy == 0u;"),
            ("busy |= cells[k].x * sign(side) < 2.99 || any(wide(state[k]) != settled)\n                || any(state[k] != other_state[k]);", "busy += select(0u, 1u, cells[k].x * sign(side) < 2.99 || any(wide(state[k]) != settled)\n                || any(state[k] != other_state[k]));"),
            ("= u32(busy);", "= min(busy, 1u);")],
  "part": [("var both = false;", "var both = 0u;"), ("both |= labelled(min(corner + vec2i(k & 7, k >> 3u), vec2i(u.size) - 1)) != own;", "both += select(0u, 1u, labelled(min(corner + vec2i(k & 7, k >> 3u), vec2i(u.size) - 1)) != own);"), ("select(u32(own), 2u, both)", "select(u32(own), 2u, both > 0u)")],
  "alone": [("var near = own == 2u;", "var near = select(0u, 1u, own == 2u);"), ("near |= flags[square(vec2u(q))] != own;", "near += select(0u, 1u, flags[square(vec2u(q))] != own);"), ("= u32(near);", "= min(near, 1u);")],
  "fringe": [("    var near = false;\n    for (var j = 0; j < 8; j++) {", "    var near = 0u;\n    for (var j = 0; j < 8; j++) {"), ("near |= abs(kept_distance(held(corner + 2 * vec2i(i, j)))) < u.votes.z;", "near += select(0u, 1u, abs(kept_distance(held(corner + 2 * vec2i(i, j)))) < u.votes.z);"), ("select(0.0, 1.0, near)", "select(0.0, 1.0, near > 0u)")],
}
def spelled(new):
    s = source()
    if OLD["differ"][0] not in s: print("  (the counted `differ` is not in this source)")
    if not new: return s.replace(*OLD["differ"])
    for name, subs in NEW.items():
        for a, b in subs: assert s.count(a) == 1, (name, a, s.count(a)); s = s.replace(a, b)
    return s
W, H = 320, 180
def scene():
    im = np.empty((H, W, 3)); im[:] = (.3, .5, .7)
    for i in range(8): im[:, i * 40 + 7:i * 40 + 16] = (.5, .62, .4)
    def b(x, y, w, h, c): im[y:y + h, x:x + w] = c
    b(147, 20, 26, 26, (.75, .55, .45)); [b(135 + 10 * i, 46, 10, 50, (.75, .75, .8) if i % 2 == 0 else (.2, .25, .5)) for i in range(5)]
    b(139, 96, 16, 60, (.12, .13, .2)); b(165, 96, 16, 60, (.12, .13, .2)); return texture(np.dstack([np.round(im * 255), np.full((H, W), 255)]))
def squares(size): return [up(v, 8) for v in size]
FAR = int(__import__("re").search(r"const FAR: i32 = (\d+);", source()).group(1))
class Watched(Cutter):
    """Object Matte with every pass of these looked at."""
    seen = None
    def run(s, entry, u, ways, size, times=1):
        if entry == "tally": return s.tally(u, ways, size)
        if entry not in ("rouse", "part", "alone", "differ") or s.enc: return super().run(entry, u, ways, size, times)
        b = ways[0]; w, h = struct.unpack_from("<2I", u, 32); n = w * h; given = [rd(x, np.uint32).copy() if x is not None else None for x in b]; super().run(entry, u, ways, size, times)
        clampi = lambda y, x: np.clip(y, 0, h - 1) * w + np.clip(x, 0, w - 1)
        if entry == "differ":
            marks, state, _, other = given; on = state[:2 * n].view(np.float16)[3::4] > .5; ch = on != ((other[:n] & 1) != 0); ys, xs = np.mgrid[0:h, 0:w]
            want = np.logical_and.reduce([ch[clampi(ys + j, xs + i)] for j in (-1, 0, 1) for i in (-1, 0, 1)]) | ((marks[:n].reshape(h, w) & 7) != 0); got = rd(b[2], np.float16)[:4 * n][3::4].reshape(h, w) > .5
        else:
            sw, sh = up(w, 8), up(h, 8); ys, xs = np.mgrid[0:sh, 0:sw] * 8; out = b[{"rouse": 2, "part": 2, "alone": 0}[entry]]; got = rd(out, np.uint32)[:sw * sh].reshape(sh, sw)
            if entry == "rouse":
                f = given[0][:2 * n].view(np.float32)[0::2]; st, other = given[1][:2 * n].reshape(n, 2), given[3][:2 * n].reshape(n, 2); ha = st.view(np.float16).reshape(n, 4); side = f[ys * w + xs]; want = np.abs(side) < 2.99; neg = side < 0
                for j in range(-1, 9):
                    for i in range(-1, 9):
                        k = clampi(ys + j, xs + i); set_ = np.stack([neg * 1., 0 * side, 0 * side, neg * 1.], -1); want |= (f[k] * np.sign(side) < 2.99) | (ha[k] != set_).any(-1) | (st[k] != other[k]).any(-1)
            if entry == "part":
                kind = given[0][:n] & 7; on = np.where(kind == 0, given[1][:2 * n].view(np.float16)[3::4] > .5, (kind == 1) | (kind == 3)); own = on[ys * w + xs]; both = np.zeros_like(own)
                for k in range(1, 64): both |= on[np.minimum(ys + (k >> 3), h - 1) * w + np.minimum(xs + (k & 7), w - 1)] != own
                want = both; got = got == 2
            if entry == "alone":
                fl = given[1][:sw * sh]; sq = lambda y, x: (np.clip(y, 0, h - 1) // 8) * sw + np.clip(x, 0, w - 1) // 8; own = fl[sq(ys, xs)]; want = own == 2
                for j in range(-FAR, FAR + 1, 8):
                    for i in range(-FAR, FAR + 1, 8): want |= fl[sq(ys + j, xs + i)] != own
            got = got != 0
        t = s.seen.setdefault(entry, [0, 0, 0, 0, 0]); t[0] += 1; t[1] += int((got != want).sum()); t[2] += want.size; t[3] += int(want.sum()); t[4] += int(got.sum())
    def tally(s, u, ways, size):
        """An array written at places worked out while it runs: every block's sums against the processor's."""
        b = ways[0]; w, h = struct.unpack_from("<2I", u, 32); n = w * h; axis = struct.unpack_from("<I", u, 76)[0]; weight = struct.unpack_from("<f", u, 100)[0]; odd = struct.unpack_from("<I", u, 124)[0]; P_ = cut.PARTS; planes = getattr(cut, "PLANES", 4)
        pic = rd(b[0], np.uint8)[:4 * n].reshape(n, 4).astype(np.float64); kind = rd(b[1], np.uint32)[:n] & 7; lab = rd(b[2], np.float16)[:4 * n][3::4] > .5; parts = rd(b[3], np.float32)[:2 * P_ * 24].reshape(2 * P_, 24).astype(np.float64).copy(); super().run("tally", u, ways, size)
        on = (kind == 1) | ((kind != 2) & lab); c = pic[:, :3]
        def dens(q):
            d = c - q[1:4]; i, m = q[4:8], q[8:12]; return m[2] - .5 * (d[:, 0] * (i[0] * d[:, 0] + 2 * (i[1] * d[:, 1] + i[2] * d[:, 2])) + d[:, 1] * (i[3] * d[:, 1] + 2 * m[0] * d[:, 2]) + m[1] * d[:, 2] ** 2)
        part = np.zeros(n, int); D = np.stack([dens(q) for q in parts])
        for side in (True, False):
            at = on == side; o = 0 if side else P_
            if axis <= planes:
                best = np.zeros(n, int)
                for k in range(1, axis): q = parts[o + k]; best = np.where((q[20].astype(int) == best) & (c @ q[16:19] > q[19]), k, best)
            else: best = D[o:o + P_].argmax(0)
            part = np.where(at, best, part)
        if odd:
            mix = lambda o: np.maximum(np.logaddexp.reduce(D[o:o + P_], 0), -1e9) - np.log(max(parts[o:o + P_, 0].sum(), 1)); a, r = mix(0), mix(P_); f = np.where(a < -28, np.clip(r + 28, 0, 10), np.clip(np.maximum(r, -28) - a, -10, 10)); part = np.where(np.where(on, f, -f) > float(__import__("re").search(r"const ODD: f32 = ([\d.]+)", s.wgsl).group(1)), P_ - 1, part)
        ys, xs = np.divmod(np.arange(n), w); block = (ys // 16) * up(w, 16) + xs // 16; ok = pic[:, 3] > 127; wt = np.where((kind == 1) | (kind == 2), weight, 1.) * ok; slot = (block * 2 * P_ + np.where(on, 0, P_) + part)
        val = np.stack([np.ones(n), c[:, 0], c[:, 1], c[:, 2], c[:, 0] ** 2, c[:, 0] * c[:, 1], c[:, 0] * c[:, 2], c[:, 1] ** 2, c[:, 1] * c[:, 2], c[:, 2] ** 2], 1) * wt[:, None]; blocks = up(w, 16) * up(h, 16); want = np.stack([np.bincount(slot, val[:, k], blocks * 2 * P_) for k in range(10)], 1); got = rd(b[4], np.float32)[:want.size].reshape(want.shape).astype(np.float64)
        moved = np.abs(got[:, 0] - want[:, 0]).sum() / 2; bad = int((np.abs(got.sum(0) - want.sum(0)) > 1e-3 * np.abs(want.sum(0)) + 1).any()) or int(moved > .002 * n) or int((np.abs(got - want)[np.abs(got[:, 0] - want[:, 0]) < .5] > 1e-3 * np.abs(want[np.abs(got[:, 0] - want[:, 0]) < .5]) + 1).any())
        t = s.seen.setdefault("tally %s" % ("odd" if odd else "planes" if axis <= planes else "likeliest"), [0, 0, 0, 0, 0]); t[0] += 1; t[1] += bad; t[2] += n; t[3] += int(want[:, 0].sum()); t[4] += int(got[:, 0].sum()); s.moved = max(getattr(s, "moved", 0), moved)
PAINTED_IS = __import__("re").findall(r"const (FOREGROUND|BACKGROUND|PAINTED|KIND)\w*: u32 = (\w+);", source()); assert dict(PAINTED_IS).get("FOREGROUND") == "1u" and dict(PAINTED_IS).get("PAINTED") == "3u", PAINTED_IS
def fringe(c, matte, far):
    w, h = c.size; sw, sh = squares(c.size); t = dev.create_texture(size=(sw, sh, 1), format="rgba16float", usage=wgpu.TextureUsage.STORAGE_BINDING | wgpu.TextureUsage.COPY_SRC); c.run("fringe", c.uniform(0, 0).f(104, far), [[matte, t.create_view()]], (sw, sh))
    row = (8 * sw + 255) // 256 * 256; b = np.frombuffer(dev.queue.read_texture({"texture": t}, {"bytes_per_row": 8 * sw, "rows_per_image": sh}, (sw, sh, 1)), np.float16).reshape(sh, sw, 4)[..., 0] > .5
    v = c.read(matte, np.uint16)[:w * h]; d = np.abs(((v & 127) / np.float32(126) - np.float32(.5)) * np.float32(2 * FAR)); ys, xs = np.mgrid[0:sh, 0:sw] * 8 - 4; want = np.zeros((sh, sw), bool)
    for j in range(8):
        for i in range(8): want |= d[np.clip(ys + 2 * j, 0, h - 1) * w + np.clip(xs + 2 * i, 0, w - 1)] < far
    return b, want
X = scene(); Z = flow(np.zeros((H, W, 2)), np.zeros((H, W, 2))); mattes = {}
for new in (False, True):
    print("== Object Matte, %s" % ("counted" if new else "as `|=` and `&=`")); c = Watched((W, H), spelled(new)); c.seen = {}; c.rim = 16.; c.stays = True
    together = c.together; c.together = lambda f: f()   # one pass at a time, to look between them
    m = c.select(X, [((160, 30), (150, 140), 4., FG)]); m = c.follow(X, m, Z, []); m = c.follow(X, m, Z, [((186, 55), (186, 85), 4., BG)]); m = c.follow(X, m, Z, [])
    for k, (runs, bad, n, want, got) in c.seen.items(): bad and wrong.append("%s%s" % (k, " counted" if new else "")); print("  %-15s %3d runs, %s" % (k, runs, "right (%d of %d squares or cells true)" % (want, n) if not bad else "WRONG in %d of %d; true %d, should be %d" % (bad, n, got, want)))
    print("  (tally: most cells of one run in another part than the processor puts them: %.0f)" % c.moved)
    for far in (4., 15.2): say("fringe%s, outline within %g cells" % (" counted" if new else "", far), *fringe(c, m, far))
    mattes[new] = c.of(m)
print("  the matte of both spellings: %d cells apart" % (mattes[False] != mattes[True]).sum())

# ---- the other shaders ----
def pipe(code, entry, kinds):
    layout = dev.create_bind_group_layout(entries=[{"binding": n, "visibility": 4, **k} for n, k in kinds.items()]); return dev.create_compute_pipeline(layout=dev.create_pipeline_layout(bind_group_layouts=[layout]), compute={"module": dev.create_shader_module(code=code), "entry_point": entry}), layout
UNI = {"buffer": {"type": "uniform"}}; TEX = {"texture": {"sample_type": "unfilterable-float"}}; RO = {"buffer": {"type": "read-only-storage"}}; RW = {"buffer": {"type": "storage"}}; OUT = {"storage_texture": {"access": "write-only", "format": "rgba16float"}}
def tex(a, fmt="rgba32float"):
    h, w = a.shape[:2]; a = np.ascontiguousarray(a, np.float32); t = dev.create_texture(size=(w, h, 1), format=fmt, usage=wgpu.TextureUsage.TEXTURE_BINDING | wgpu.TextureUsage.COPY_DST); dev.queue.write_texture({"texture": t}, a.tobytes(), {"bytes_per_row": a.nbytes // h, "rows_per_image": h}, (w, h, 1)); return t.create_view()
def draw(code, entry, kinds, res, size):
    p, layout = pipe(code, entry, kinds); t = dev.create_texture(size=(*size, 1), format="rgba16float", usage=wgpu.TextureUsage.STORAGE_BINDING | wgpu.TextureUsage.COPY_SRC); o = next(n for n, k in kinds.items() if k is OUT)
    ub = dev.create_buffer_with_data(data=bytes(res[0]), usage=wgpu.BufferUsage.UNIFORM); buf = lambda r: r if isinstance(r, wgpu.GPUTextureView) else {"buffer": dev.create_buffer_with_data(data=r.tobytes(), usage=U)}
    g = dev.create_bind_group(layout=layout, entries=[{"binding": 0, "resource": {"buffer": ub}}] + [{"binding": n, "resource": t.create_view() if n == o else buf(res[n])} for n in kinds if n]); e = dev.create_command_encoder(); q = e.begin_compute_pass(); q.set_pipeline(p); q.set_bind_group(0, g); q.dispatch_workgroups(up(size[0], 8), up(size[1], 8), 1); q.end(); dev.queue.submit([e.finish()])
    return np.frombuffer(dev.queue.read_texture({"texture": t}, {"bytes_per_row": 8 * size[0], "rows_per_image": size[1]}, (*size, 1)), np.float16).reshape(size[1], size[0], 4).astype(np.float64)
file = lambda f: open(R + f, encoding="utf8").read()

# ---- 2. the puppet: clear pictures over each other, two triangles meet in an edge ----
def puppet(new):
    s = file("shaders/channel_math.wgsl") + file("shaders/stored.wgsl") + file("shaders/image_grid.wgsl") + file("effects/puppet.wgsl"); s = s.replace("WORKING_FORMAT", "rgba16float"); S = 64; T = 16
    if new:
        for a, b in (("var again = false;", "var again = 0u;"), ("again |= distance(seen[i], read_at) < 0.05;", "again += select(0u, 1u, distance(seen[i], read_at) < 0.05);"), ("if again { continue; }", "if again > 0u { continue; }")): assert s.count(a) == 1, a; s = s.replace(a, b)
    ys, xs = np.mgrid[0:S, 0:S]; al = .3 + .3 * ((xs // 8 + ys // 8) % 2); im = np.dstack([xs / S * al, ys / S * al, .5 * al, al]).astype(np.float32)
    # In front a square in two triangles, moved by 3; behind it one from another place of the layer; a third pair further back.
    def quad(x0, y0, x1, y1, dx, dy): a, b, c_, d = [(x, y, x + dx, y + dy) for x, y in ((x0, y0), (x1, y0), (x0, y1), (x1, y1))]; return [(a, b, c_), (b, d, c_)]
    tris = np.array(quad(4, 4, 44, 44, 3, 5) + quad(12.5, 8.5, 60.5, 56.5, -9, 2) + quad(2, 20, 62, 62, 0, -11), np.float32); cols = S // T; lists = [list(range(len(tris)))] * (cols * cols)
    head, tail = [], []; [(head.extend((2 * len(lists) + len(tail), len(l))), tail.extend(l)) for l in lists]; u = Uni().f(0, 0., 0., 1.).i(12, 0, S, S).i(32, 0, 0, S, S).i(48, cols, len(tris), 1)
    got = draw(s, "main", {0: UNI, 1: TEX, 2: OUT, 3: RO, 4: RO}, {0: bytes(u)[:64], 1: tex(im), 3: tris.reshape(-1), 4: np.array(head + tail, np.uint32)}, (S, S)); want = np.zeros((S, S, 4)); layers = np.zeros((S, S), int)
    def load(x, y): return im[y, x] if 0 <= x < S and 0 <= y < S else np.zeros(4)
    for y in range(S):
        for x in range(S):
            color = np.zeros(4); seen = []
            for t in tris.astype(np.float64):
                a, b, c_ = t; v0, v1, v2 = b[:2] - a[:2], c_[:2] - a[:2], np.array((x + .5, y + .5)) - a[:2]; den = v0[0] * v1[1] - v1[0] * v0[1]; p, r = (v2[0] * v1[1] - v1[0] * v2[1]) / den, (v0[0] * v2[1] - v2[0] * v0[1]) / den; w = 1 - p - r
                if min(p, r, w) < -1e-4: continue
                at = a[2:] * w + b[2:] * p + c_[2:] * r
                if any(np.hypot(*(q - at)) < .05 for q in seen): continue
                seen.append(at); q = at - .5; f = q - np.floor(q); i, j = np.floor(q).astype(int); color = color + (1 - color[3]) * ((load(i, j) * (1 - f[0]) + load(i + 1, j) * f[0]) * (1 - f[1]) + (load(i, j + 1) * (1 - f[0]) + load(i + 1, j + 1) * f[0]) * f[1])
            want[y, x] = color; layers[y, x] = len(seen)
    off = np.abs(got - want).max(-1) > .004; name = "puppet%s" % (" counted" if new else ""); off.any() and wrong.append(name)
    print("  %-62s %s" % (name, "right (%d pixels with two or three pictures over each other)" % (layers > 1).sum() if not off.any() else "WRONG in %d of %d pixels, most by %.3f; with one picture %d, with more %d" % (off.sum(), off.size, np.abs(got - want).max(), (off & (layers < 2)).sum(), (off & (layers > 1)).sum())))
print("== the puppet"); [puppet(n) for n in (False, True)]

# ---- 3. the cards ----
def cards(new, inside):
    s = file("categories/simulation/particles/cards.wgsl"); S = 64
    subs = (("known = known || numbers[k] == n;", "known += select(0u, 1u, numbers[k] == n);"), ("var known = false;", "var known = 0u;"), ("if !known {", "if known == 0u {"), ("edges = edges || !wholes[k];", "edges += select(1u, 0u, wholes[k]);"), ("var edges = false;", "var edges = 0u;"), ("if !edges {", "if edges == 0u {"))
    if new:
        for a, b in subs: assert s.count(a) == 1, a; s = s.replace(a, b)
    if inside: a = "    textureStore(out, id.xy, sum);"; assert s.count(a) == 1; s = s.replace(a, "    textureStore(out, id.xy, vec4f(f32(count), f32(found), %s, 1.0));" % ("f32(min(edges, 1u))" if new else "select(0.0, 1.0, edges)"))
    ys, xs = np.mgrid[0:S, 0:S]; al = np.where((xs // 16) % 2, 1., .6); im = np.dstack([xs / S * al, ys / S * al, .5 * al, al]); cw = np.zeros((4, 24, 4)); hold = np.zeros((16, S, S)) - 1
    for n in range(16):
        cx, cy = n % 4, 3 - n // 4; mx, my = (cx + .5) * 16 - 32, (cy + .5) * 16 - 32; z = 1.
        if n % 3 == 1: mx += 4.3; my -= 2.6; z = 1.25
        for i, r in enumerate(((z, 0, -mx * z), (0, z, -my * z), (0, 0, z), (mx, my, 0), (1, 0, 0), (0, 1, 0))): cw[cy, 6 * cx + i, :3] = r
        px, py = np.abs(xs + .5 - 32 - mx), np.abs(ys + .5 - 32 - my); hold[n] = np.where((px < 8.5) & (py < 8.5), z + n * 1e-3, -1)
    o = np.argsort(-hold, 0); v = np.take_along_axis(hold, o, 0); first, second = [np.dstack([np.where(v[i] > 0, o[i] + 1, 0)] + [np.zeros((S, S))] * 3) for i in (0, 1)]; u = bytearray(352); f = lambda at, *q: struct.pack_into("<%df" % len(q), u, at, *q)
    f(0, -32, -32); f(16, 0, 0, S, S); f(80, 0, 0, -100, 0); f(96, 0, 0, -100, 1); f(112, 0, 0, 0, 1); f(128, 0, 0, 1, 1); f(144, S, S); struct.pack_into("<2I", u, 152, 4, 4); f(336, 1, 1, S, S)
    return draw(s, "paint", {0: UNI, 1: TEX, 2: TEX, 6: TEX, 7: TEX, 8: TEX, 9: OUT}, {0: u, 1: tex(im), 2: tex(np.zeros((1, 1, 4))), 6: tex(cw), 7: tex(first), 8: tex(second)}, (S, S))
print("== the cards"); path = os.path.join(HERE, "cards.npz"); got = {(n, i): cards(n, i) for n in (False, True) for i in (False, True)}
if "save" in sys.argv: np.savez_compressed(path, picture=got[True, False].astype(np.float16), inside=got[True, True].astype(np.uint8))
ref = np.load(path)
for (n, i), a in got.items():
    r = ref["inside" if i else "picture"].astype(np.float64); off = np.abs(a - r).max(-1) > (.004 if not i else 0); name = "cards%s, %s" % (" counted" if n else "", "how many, how many count, edges" if i else "the picture"); off.any() and wrong.append(name)
    print("  %-62s %s" % (name, "as on the Mac" + (" (cards up to %d, with an edge %d pixels, without %d)" % (r[..., 0].max(), (r[..., 2] > 0).sum(), (r[..., 2] == 0).sum()) if i else "") if not off.any() else "WRONG in %d of %d pixels: %s" % (off.sum(), off.size, [int((a[..., k] != r[..., k]).sum()) for k in range(3)])))

# ---- 4. the spellings ----
print("== spellings, 9 cells around each of 64 x 64"); rng = np.random.default_rng(3); S = 64; yy, xx = np.mgrid[0:S, 0:S]
blob = (((yy // 9 + xx // 13) % 3) != 0) ^ (rng.random((S, S)) < .01); lab = rng.random((S, S)) < .5; half = np.stack([rng.random((S, S)), np.where(blob ^ lab, 1., 0.)], -1).astype(np.float16)
HEAD = """@group(0) @binding(0) var<uniform> u: vec4u; @group(0) @binding(1) var<storage, read> b: array<u32>; @group(0) @binding(2) var<storage, read> h: array<u32>; @group(0) @binding(3) var<storage, read_write> o: array<u32>;
fn held(p: vec2i) -> u32 { let q = clamp(p, vec2i(0), vec2i(u.xy) - 1); return u32(q.y) * u.x + u32(q.x); }
fn plain(i: u32) -> bool { return (b[i] & 2u) != 0u; }
fn mixed(i: u32) -> bool { return (unpack2x16float(h[i]).y > 0.5) != ((b[i] & 1u) != 0u); }
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3u) { let p = vec2i(id.xy); if any(id.xy >= u.xy) { return; } LOOP o[id.y * u.x + id.x] = select(0u, 1u, r); }"""
one = "for (var k = 0; k < 9; k++) { let v = IS; BODY }"; two = "for (var j = -1; j <= 1; j++) { for (var i = -1; i <= 1; i++) { let v = IS2; BODY } }"; uneven = "for (var k = 0; k < i32(u.z); k++) { let v = IS; BODY }"
AT = {one: "p + vec2i(k % 3, k / 3) - 1", two: "p + vec2i(i, j)", uneven: "p + vec2i(k % 3, k / 3) - 1"}
IS = {"function": "%s(held(AT))", "written out": None}; out = {"plain": "(b[held(AT)] & 2u) != 0u", "mixed": "(unpack2x16float(h[held(AT)]).y > 0.5) != ((b[held(AT)] & 1u) != 0u)"}
WAYS = {"all: r &= v": ("var r = true;", "r &= v;", ""), "all: r = r && v": ("var r = true;", "r = r && v;", ""), "all: if !v { r = false; }": ("var r = true;", "if !v { r = false; }", ""), "all: if !v { r = false; break; }": ("var r = true;", "if !v { r = false; break; }", ""), "all: counted": ("var n = 0u;", "n += select(0u, 1u, v);", "let r = n == 9u;"),
        "any: r |= v": ("var r = false;", "r |= v;", ""), "any: r = r || v": ("var r = false;", "r = r || v;", ""), "any: if v { r = true; }": ("var r = false;", "if v { r = true; }", ""), "any: if v { r = true; break; }": ("var r = false;", "if v { r = true; break; }", ""), "any: counted": ("var n = 0u;", "n += select(0u, 1u, v);", "let r = n > 0u;")}
bits = dev.create_buffer_with_data(data=(lab * 1 + blob * 2).astype(np.uint32).tobytes(), usage=U); halves = dev.create_buffer_with_data(data=half.tobytes(), usage=U); ub = dev.create_buffer_with_data(data=struct.pack("<4I", S, S, 9, 0), usage=wgpu.BufferUsage.UNIFORM)
near = [blob[np.clip(yy + j, 0, S - 1), np.clip(xx + i, 0, S - 1)] for j in (-1, 0, 1) for i in (-1, 0, 1)]; truth = {"all": np.logical_and.reduce(near), "any": np.logical_or.reduce(near)}; flipped = {"all": np.logical_and.reduce([~v for v in near]), "any": np.logical_or.reduce([~v for v in near])}
rows = {}
for way, (a, body, z) in WAYS.items():
    for loop, ln in ((one, "one loop"), (two, "two loops"), (uneven, "a bound from outside")):
        for how in IS:
            for what in ("plain", "mixed"):
                v = ("%s(held(%s))" % (what, AT[loop])) if how == "function" else out[what].replace("AT", AT[loop]); code = HEAD.replace("LOOP", a + " " + loop.replace("IS2", v).replace("IS", v).replace("BODY", body) + " " + z); o = dev.create_buffer(size=4 * S * S, usage=U)
                p, layout = pipe(code, "main", {0: UNI, 1: RO, 2: RO, 3: RW}); e = dev.create_command_encoder(); q = e.begin_compute_pass(); q.set_pipeline(p); q.set_bind_group(0, dev.create_bind_group(layout=layout, entries=[{"binding": n, "resource": {"buffer": r}} for n, r in enumerate((ub, bits, halves, o))])); q.dispatch_workgroups(8, 8, 1); q.end(); dev.queue.submit([e.finish()])
                got = rd(o, np.uint32).reshape(S, S) != 0; n = int((got != truth[way[:3]]).sum()); rows.setdefault(way, []).append((n, int(got.sum()), "%s, %s, %s" % (ln, how, what)))
for way, r in rows.items():
    bad = [x for x in r if x[0]]; bad and wrong.append("spelling " + way); print("  %-36s %s" % (way, "right all %d times" % len(r) if not bad else "WRONG %d of %d times: %s" % (len(bad), len(r), "; ".join("%s (%d cells, %s)" % (w, n, "all true" if g == S * S else "all false" if g == 0 else "%d true" % g) for n, g, w in bad))))
print("should be: all %d, any %d of %d" % (truth["all"].sum(), truth["any"].sum(), S * S)); print("WRONG:" if wrong else "nothing wrong", ", ".join(wrong)); print("%.0f s" % (time.time() - START))
