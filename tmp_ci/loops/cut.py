"""The segmentation of Object Matte (cut.rs + cut.wgsl of the worktree) from Python, on this Mac's graphics chip: tries of the real shader without a build.
Cutter(size, wgsl=None).select(picture, strokes), .follow(picture, flow, strokes, how) with how(cutter) = what `correct` does."""
import math, os, struct, numpy as np, wgpu
R = os.environ["ROTO_SRC"]
def source(base=False):
    """The shader of the worktree; `base`: that of the version the branch began from."""
    import subprocess
    base = base and "ROTO_SRC" not in os.environ
    read = lambda f: subprocess.run(["git", "-C", R, "show", "ffe082ede3:./" + f], capture_output=True, text=True, check=True).stdout if base else open(R + f, encoding="utf8").read()
    import re; cap = lambda t: t.replace("+ u.gain.z * color_preference(p) + color_of_all(p);", "+ u.gain.z * color_preference(p) + clamp(color_of_all(p), -%s, %s);" % (os.environ["CAP"], os.environ["CAP"])) if "CAP" in os.environ else t
    away = lambda t: re.sub(r"const AWAY: f32 = [\d.]+;", "const AWAY: f32 = %s;" % os.environ["AWAY"], t) if "AWAY" in os.environ else t
    odd = lambda t: re.sub(r"const ODD: f32 = [\d.]+;", "const ODD: f32 = %s;" % os.environ["ODD"], t) if "ODD" in os.environ else t
    return away(cap(odd("".join(read(f) for f in ("shaders/channel_math.wgsl", "shaders/stored.wgsl", "shaders/image_grid.wgsl", "effects/temporal/flow_sampling.wgsl", "categories/matte/roto/cut.wgsl")))))
TILE = (8, 8); T = {}; HERE = os.path.dirname(os.path.abspath(__file__))
def table():
    import re
    s = open(R + "categories/matte/roto/cut.rs", encoding="utf8").read(); s = s[s.index("const PASSES"):]; s = s[:s.index("];")]
    for n, slots, w in re.findall(r'\("(\w+)", &\[([\d, ]*)\], (TILE|\[[\d, ]+\])\)', s): T[n] = ([int(v) for v in slots.split(",")], (8, 8) if w == "TILE" else tuple(int(v) for v in w[1:-1].split(","))[:2])
table(); BIN = 1728; PLANES = 4; PARTS = 5 if "PLANES: u32" in open(R + "categories/matte/roto/cut.wgsl").read() else 4; COLORS = 2 * PARTS * 96; STEPS = (60, 40, 30); FG, BG = 1, 2
adapter = wgpu.gpu.request_adapter_sync(power_preference="high-performance", force_fallback_adapter="ROTO_SOFTWARE" in os.environ); dev = adapter.request_device_sync(required_limits={"max-storage-buffers-per-shader-stage": 10, "max-storage-buffer-binding-size": 1 << 27, "max-buffer-size": 1 << 28})
U = wgpu.BufferUsage.STORAGE | wgpu.BufferUsage.COPY_DST | wgpu.BufferUsage.COPY_SRC
up = lambda n, d: -(-n // d)
class Uni(bytearray):
    def __init__(s): super().__init__(128)
    def f(s, at, *v): struct.pack_into("<%df" % len(v), s, at, *v); return s
    def i(s, at, *v): struct.pack_into("<%dI" % len(v), s, at, *v); return s
class Cutter:
    kernels = {}
    def __init__(s, size, wgsl=None, search=25., pull=1.):
        s.wgsl = wgsl or source(); s.size = size; s.step = max(1, int(max(size) / 960. + .5)); assert s.step == 1; s.search_px, s.pull = search, pull; s.carried = False; s.near = 0.; s.bounds = (0,) * 4; s.least = 0.
        s.levels, at = [], tuple(size)
        while True:
            n = at[0] * at[1]; s.levels.append(dict(size=at, cells=s.buf(8 * n), states=[s.buf(8 * n), s.buf(8 * n)], cur=0))
            if len(s.levels) > 1 and min(at) <= 4: break
            at = tuple(up(v, 2) for v in at)
        r = 1 + (min(size) > 70); s.looks = [dict(picture=s.buf(4 * l["size"][0] * l["size"][1]), marks=s.buf(4 * l["size"][0] * l["size"][1]), contrast=s.buf(16)) for l in s.levels[:r]]
        n = size[0] * size[1]; most = max(np.prod(s.tiles(l["size"])[0]) for l in s.levels[:2]); s.votes = [s.buf(max(int(most) * 8 * BIN, 4 * n)) for _ in "ab"]
        b = [up(v, 16) for v in s.levels[r - 1]["size"]]; s.parts = s.buf(COLORS); s.sums = s.buf(max(b[0] * b[1], up(size[0], 16) * up(size[1], 16)) * 80 * PARTS); s.spans = s.buf(4 * n); s.before = s.buf(4 * n); s.forecast = s.buf(8 * n); s.lumas = [s.buf(4 * n), s.buf(4 * n)]; s.held = s.lumas[1]; s.enc = None
    def buf(s, n, data=None):
        return dev.create_buffer_with_data(data=data, usage=U) if data is not None else dev.create_buffer(size=max(int(n), 16), usage=U)
    def tiles(s, size): t = max(4, int(max(size) / 24. + .5)); return (up(size[0], t), up(size[1], t)), t
    def coarsest(s): return next((k for k, l in enumerate(s.levels) if min(l["size"]) <= 70), len(s.levels) - 1)
    def longer(s): return float(max(s.size))
    def kernel(s, entry):
        k = (hash(s.wgsl), entry)
        if k not in s.kernels:
            slots = T[entry][0]; kind = lambda n: {"texture": {"sample_type": "unfilterable-float"}} if n == 1 else {"storage_texture": {"access": "write-only", "format": "rgba16float"}} if n == 20 else {"buffer": {"type": "read-only-storage" if n % 2 == 0 else "storage"}}
            layout = dev.create_bind_group_layout(entries=[{"binding": 0, "visibility": 4, "buffer": {"type": "uniform"}}] + [{"binding": n, "visibility": 4, **kind(n)} for n in slots])
            m = s.kernels.setdefault((k[0], "module"), None) or dev.create_shader_module(code=s.wgsl.replace("WORKING_FORMAT", "rgba16float")); s.kernels[(k[0], "module")] = m
            s.kernels[k] = (dev.create_compute_pipeline(layout=dev.create_pipeline_layout(bind_group_layouts=[layout]), compute={"module": m, "entry_point": entry}), layout)
        return s.kernels[k]
    def run(s, entry, u, ways, size, times=1):
        pipe, layout = s.kernel(entry); slots, work = T[entry]; ub = dev.create_buffer_with_data(data=bytes(u), usage=wgpu.BufferUsage.UNIFORM)
        groups = [dev.create_bind_group(layout=layout, entries=[{"binding": 0, "resource": {"buffer": ub}}] + [{"binding": n, "resource": r if hasattr(r, "_is_view") or isinstance(r, wgpu.GPUTextureView) else {"buffer": r}} for n, r in zip(slots, w)]) for w in ways]
        for w in ways: assert len(w) == len(slots), entry
        e = None if s.enc else dev.create_command_encoder(); p = s.enc or e.begin_compute_pass(); p.set_pipeline(pipe); size = tuple(size) + (1,) * (2 - len(tuple(size))); work = tuple(work) + (1,) * (2 - len(work))
        for i in range(times): p.set_bind_group(0, groups[i % len(ways)]); p.dispatch_workgroups(up(size[0], work[0]), up(size[1], work[1]), 1)
        if e: p.end(); dev.queue.submit([e.finish()])
    def together(s, f):
        """What `f` runs in one compute pass, as BAE does."""
        e = dev.create_command_encoder(); s.enc = e.begin_compute_pass(); f(); s.enc.end(); s.enc = None; dev.queue.submit([e.finish()])
    def clear(s, b): e = dev.create_command_encoder(); e.clear_buffer(b, 0, b.size); dev.queue.submit([e.finish()])
    def copy(s, a, ao, b, bo, n): e = dev.create_command_encoder(); e.copy_buffer_to_buffer(a, ao, b, bo, n); dev.queue.submit([e.finish()])
    def uniform(s, level, other):
        size = s.levels[level]["size"]; o = s.levels[min(other, len(s.levels) - 1)]["size"]; (x, y), t = s.tiles(size); share = max(size) / 960.
        return Uni().i(32, *size, *o, x, y, t).f(60, float(1 << level), 0., 0.).f(80, *((10., .5, 1., 3.) if s.carried else (120., .5, 2., 3.))).f(96, 2 * share * share, 2. if level == 0 else 5., s.longer() / 32., 0.).i(112, 0)
    def seeds(s, strokes):
        d = b"".join(struct.pack("<5fI8x", *a, *b, r, m) for (a, b, r, m) in strokes); return s.buf(0, d or bytes(32))
    def look_again(s, tex, levels):
        for l in levels:
            if l >= len(s.looks): continue
            u = s.uniform(l, max(l - 1, 0)); size = s.levels[l]["size"]
            if l == 0: u.f(0, 0., 0., 1.).i(12, 0, *s.size); s.run("load", u, [[tex, s.looks[0]["picture"], s.lumas[0]]], size)
            else: s.run("halve_picture", u, [[s.looks[0]["picture"], s.looks[1]["picture"]]], size)
            s.clear(s.looks[l]["contrast"]); s.run("measure", u, [[s.looks[l]["picture"], s.looks[l]["contrast"]]], size)
    def look(s, tex, levels): s.looks[0]["picture"], s.before = s.before, s.looks[0]["picture"]; s.lumas.reverse(); s.look_again(tex, range(levels))
    def classify(s, seeds, count):
        for l in range(len(s.looks)):
            u = s.uniform(l, l).i(72, count); s.carried or u.f(104, s.near); s.run("classify", u, [[seeds, s.looks[l]["marks"]]], s.levels[l]["size"])
    def state(s, l): return s.levels[l]["states"][s.levels[l]["cur"]]
    rim = None
    def count(s, l, picture, bare, band, stroke=None):
        u = s.uniform(l, l).i(116, int(bare)).f(108, band); stroke and u.f(100, stroke).i(120, 1); size = s.levels[l]["size"]; a, b = s.votes; s.clear(a); s.run("vote", u, [[picture, a, s.looks[l]["marks"], s.state(l)]], size); (x, y), _ = s.tiles(size)
        for k in range(5): u.i(76, k); s.run("smooth_votes", u, [[a, b] if k % 2 == 0 else [b, a]], (2 * x * y * BIN,))
    def weigh(s, l): k = s.looks[l]; s.count(l, k["picture"], False, 0.); s.run("weigh", s.uniform(l, l), [[k["picture"], k["marks"], k["contrast"], s.votes[1], s.levels[l]["cells"]]], s.levels[l]["size"])
    stays = False
    def mix(s, l, odd=False):
        k = s.looks[l]; size = s.levels[l]["size"]; u = s.uniform(l, l).f(100, 2.)
        for n in range(1, PLANES + 3 + odd):
            # By planes up to PLANES, then the likeliest; the first of these after a correction finds what is odd.
            u.i(76, n).i(124, int(odd and n == PLANES + 1)); s.run("tally", u, [[k["picture"], k["marks"], s.state(l), s.parts, s.sums]], [up(v, 16) for v in size]); s.run("fit", u, [[s.parts, s.sums]], (2 * PARTS, 1))
            if n < PLANES: s.run("divide", u, [[s.parts]], (2, 1))
    def favor(s, l): k = s.looks[l]; share = max(s.levels[l]["size"]) / 960.; s.run("favor", s.uniform(l, l).f(80, 200 * share, 1., s.reach, s.least, *s.bounds), [[k["picture"], k["marks"], k["contrast"], s.levels[l]["cells"], s.parts]], s.levels[l]["size"])
    def judge(s, l):
        size = s.levels[l]["size"]; share = max(size) / 960.; band = 10. * share; k = s.looks[l]; s.count(l, k["picture"], False, band)
        s.run("judge", s.uniform(l, l).f(96, 8 * share * share).f(108, band), [[k["picture"], k["marks"], k["contrast"], s.votes[1], s.levels[l]["cells"], s.state(l), s.parts]], size)
    def refine(s, l): s.run("refine", s.uniform(l, l + 1), [[s.state(l + 1), s.state(l)]], s.levels[l]["size"])
    def solve(s, top, steps):
        last = max(s.coarsest(), top)
        for l in range(top + 1, last + 1): a, b = s.levels[l - 1], s.levels[l]; st = s.state(l - 1); b["cur"] = 0; s.run("coarsen", s.uniform(l, l - 1), [[a["cells"], b["cells"], st, b["states"][0]]], b["size"])
        for l in range(last, top - 1, -1):
            if l < last: s.refine(l)
            u = s.uniform(l, l); v = s.levels[l]; a, b = s.state(l), v["states"][1 - v["cur"]]; ways = [[v["cells"], a, b, s.spans], [v["cells"], b, a, s.spans]]; n = steps + steps % 2; s.run("iterate", u, ways, v["size"], min(2, n))
            if n > 2: s.run("rouse", u, [[v["cells"], a, s.spans, b]], [up(q, 8) for q in v["size"]]); u.i(116, 1); s.run("iterate", u, ways, v["size"], n - 2)
    def pieces(s, u, state, passes):
        L = s.levels[0]["size"]; used, links, marks = s.votes[0], s.spans, s.looks[0]["marks"]; W = {"differ": lambda: [marks, s.state(0), s.levels[0]["states"][1 - s.levels[0]["cur"]], s.held], "link": lambda: [used, state, links], "join": lambda: [links], "claim": lambda: [used, marks, s.forecast, links], "prune": lambda: [used, s.state(0), links], "mend": lambda: [used, s.state(0), links, s.held]}
        for p in passes: s.run(p, u, [W[p]()], L)
    def prune(s, on_top): s.pieces(s.uniform(0, 0).i(116, int(on_top)), s.state(0), ("link", "join", "claim", "prune"))
    def learn(s, on_top):
        top = len(s.looks) - 1; s.run("begin", s.uniform(top, top).i(116, int(on_top)), [[s.looks[top]["marks"], s.state(top)]], s.levels[top]["size"])
        for _ in range(4):
            if on_top: s.weigh(top)
            else: s.mix(top); s.favor(top)
            s.solve(top, STEPS[0])
        if not on_top:
            for _ in range(2): s.judge(top); s.solve(top, STEPS[0])
        if top > 0: s.refine(0)
        s.weigh(0) if on_top else s.judge(0)
        s.solve(0, STEPS[1]); s.prune(on_top)
    def select(s, tex, strokes):
        s.carried = False; s.look(tex, 2); P = np.array([p for a, b, r, m in strokes if m == FG for p in (a, b)]); lo, hi = P.min(0), P.max(0); e = hi - lo; L = s.longer(); s.near = max(.023 - .05 * math.hypot(*e) / L, .0125) * L; x = float(max(e)); m, s.least = max(.3 * x, .1 * L), max(x, .12 * L); s.bounds = (*(lo - m), *(hi + m))
        # how far the strokes reach: the more of them there are for their spread, the less
        ink = sum(math.dist(a, b) for a, b, r, m in strokes if m == FG); wide = math.hypot(*e); sparse = min(1., wide / ink) if ink > 0 and wide > 0 else 1.; s.reach = min(max(max(float(os.environ.get("REACH", ".2")) * wide / L, float(os.environ.get("FLOOR", ".2")) * (max(0., 1 - wide / L / float(os.environ.get("FADE", ".3"))))) * sparse ** float(os.environ.get("POWER", "2")), .02), 1.) if os.environ.get("REACH") != "off" else 1e9
        s.classify(s.seeds(strokes), len(strokes)); s.learn(False); return s.finish()
    def search(s): return max(s.search_px, 2.)
    def advance(s, before, field, seeds, count):
        s.carried = True; s.copy(before, s.colors_at(), s.parts, 0, COLORS); s.classify(seeds, count); s.levels[0]["cur"] = 0; size = s.levels[0]["size"]; subject, behind = s.levels[0]["states"]; k = s.looks[0]
        s.run("recall", s.uniform(0, 0), [[subject, before]], size); s.count(0, s.before, True, 0.); s.run("separate", s.uniform(0, 0).f(0, 0., 0., 1.).i(16, *s.size), [[field, subject, before, behind]], size); n = len(s.levels)
        for e, a, b in [("gather", t - 1, t) for t in range(1, n)] + [("spread", f, f - 1) for f in range(n - 1, 0, -1)]:
            A, B = s.levels[a], s.levels[b]; s.run(e, s.uniform(b, a).i(116, int(e == "gather" and b + 1 == n)), [[A["states"][0], B["states"][0], A["states"][1], B["states"][1]]], B["size"])
        s.run("predict", s.uniform(0, 0), [[k["picture"], subject, before, s.forecast, behind, s.before]], size); s.run("soften", s.uniform(0, 0), [[s.spans, s.forecast]], size)
        s.run("prefer", s.uniform(0, 0).f(100, .18 * s.pull, s.search()), [[k["picture"], k["marks"], k["contrast"], s.votes[1], s.levels[0]["cells"], subject, s.spans, s.forecast, s.parts]], size); s.solve(0, STEPS[2]); s.prune(True)
    def hold(s): s.held = s.lumas[1]; s.run("hold", s.uniform(0, 0), [[s.held, s.state(0)]], s.levels[0]["size"])
    def halve(s): a = s.levels[0]; len(s.looks) > 1 and s.run("coarsen", s.uniform(1, 0), [[a["cells"], s.levels[1]["cells"], s.state(0), s.state(1)]], s.levels[1]["size"])
    def correct(s, tex): s.look_again(tex, range(1, 2)); s.halve(); s.carried = False; s.learn(True); s.carried = True; s.trace = s.labels(); s.mend(); s.halve(); s.mix(len(s.looks) - 1)
    def mend(s): s.together(lambda: s.pieces(s.uniform(0, 0).i(120, 1), s.levels[0]["states"][1 - s.levels[0]["cur"]], ("differ", "link", "join", "claim", "mend")))
    def colors_at(s): return 4 * up(s.size[0] * s.size[1], 2)
    def finish(s):
        u = s.uniform(0, 0).i(116, int(s.carried)); size = s.levels[0]["size"]; m = s.looks[0]["marks"]; matte = s.buf(s.colors_at() + COLORS); part, whole = s.votes; q = [up(v, 8) for v in size]
        s.run("part", u, [[m, s.state(0), whole]], q); s.run("alone", u, [[part, whole]], q); s.run("row_distance", u, [[m, s.state(0), s.spans, part]], size); s.run("column_distance", u, [[m, s.spans, matte, s.forecast, part]], (up(size[0] * size[1], 2),)); s.copy(s.parts, 0, matte, s.colors_at(), COLORS); return matte
    def now(s, tex, seeds, count):
        """`Cutter::correct` of the branch."""
        s.classify(seeds, count); s.carried = False; u = s.uniform(0, 0); k = s.looks[0]; size = s.levels[0]["size"]; s.held = s.lumas[1]; st = s.state(0)
        s.count(0, k["picture"], True, 0.); s.run("hold", u, [[k["picture"], s.held, s.votes[1], st]], size); s.count(0, k["picture"], False, 0., s.rim)
        s.run("weigh", u, [[k["picture"], k["marks"], k["contrast"], s.votes[1], s.levels[0]["cells"], s.held]], size); s.solve(0, STEPS[1]); s.prune(True); s.carried = True; s.trace = s.labels(); s.mend(); s.look_again(tex, range(1, 2)); s.halve(); s.mix(len(s.looks) - 1, s.stays)
    def follow(s, tex, matte, flow, strokes, how=None):
        """A frame further on, as roto.rs draws it. `how`: another way to correct, after the second advance there was before."""
        seeds = s.seeds(strokes); s.look(tex, 1)
        if strokes and how is None: s.advance(matte, flow, seeds, 0); s.now(tex, seeds, len(strokes)); return s.finish()
        if strokes: s.advance(matte, flow, seeds, 0); s.hold()
        s.advance(matte, flow, seeds, len(strokes))
        if strokes: how(s, tex)
        return s.finish()
    def read(s, b, dtype): return np.frombuffer(dev.queue.read_buffer(b), dtype=dtype)
    def labels(s, l=0): w, h = s.levels[l]["size"]; return (s.read(s.state(l), np.float16).reshape(h, w, 4)[..., 3] > .5)
    def of(s, matte): w, h = s.size; v = s.read(matte, np.uint16)[:w * h].reshape(h, w); return (v & 127) / 126. > .5
def texture(rgba, fmt="rgba8unorm"):
    h, w = rgba.shape[:2]; t = dev.create_texture(size=(w, h, 1), format=fmt, usage=wgpu.TextureUsage.TEXTURE_BINDING | wgpu.TextureUsage.COPY_DST); dev.queue.write_texture({"texture": t}, rgba.astype(np.uint8).tobytes(), {"bytes_per_row": 4 * w, "rows_per_image": h}, (w, h, 1)); return t.create_view()
def flow(there, back):
    """Both ways' flow (h, w, 2 in pixels) as `flow::between` leaves it."""
    v = np.round((np.concatenate([there, back], 1) + 512) * 64).astype(np.int64); return texture(np.stack([v[..., 0] >> 8, v[..., 0] & 255, v[..., 1] >> 8, v[..., 1] & 255], -1))
