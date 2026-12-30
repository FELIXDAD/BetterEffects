"""truth.py: which spellings with truth values Windows' shader compiler gets wrong (D3D12, FXC): `&`, `|`, `&=`, `|=`, `&&` with a comparison of two truth values, in a loop and without one."""
import os, sys, struct, numpy as np; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); from cut import *; from cut import dev; import cut
print("adapter:", {k: v for k, v in cut.adapter.info.items() if k in ("device", "backend_type")}); rng = np.random.default_rng(5); S = 64; a, b, c = (rng.random((S, S)) < p for p in (.5, .5, .7)); a &= ~c | b; B = lambda v: v[:, :]
bits = dev.create_buffer_with_data(data=(a * 1 + b * 2 + c * 4).astype(np.uint32).tobytes(), usage=U)
HEAD = """@group(0) @binding(0) var<storage, read> t: array<u32>; @group(0) @binding(1) var<storage, read_write> o: array<u32>;
fn at(p: vec2i) -> u32 { let q = clamp(p, vec2i(0), vec2i(63)); return u32(q.y * 64 + q.x); } fn A(p: vec2i) -> bool { return (t[at(p)] & 1u) != 0u; } fn B(p: vec2i) -> bool { return (t[at(p)] & 2u) != 0u; } fn C(p: vec2i) -> bool { return (t[at(p)] & 4u) != 0u; }
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3u) { let p = vec2i(id.xy); BODY o[id.y * 64u + id.x] = select(0u, 1u, r); }"""
sh = lambda v, k: v[np.clip(np.arange(S) + k // 3 - 1, 0, S - 1)][:, np.clip(np.arange(S) + k % 3 - 1, 0, S - 1)]
VAL = {"A != B": ("A(Q) != B(Q)", a != b), "A == B": ("A(Q) == B(Q)", a == b), "!(A != B)": ("!(A(Q) != B(Q))", a == b), "A": ("A(Q)", a), "A && B": ("A(Q) && B(Q)", a & b), "A & B": ("A(Q) & B(Q)", a & b), "A | B": ("A(Q) | B(Q)", a | b), "number != number": ("(t[at(Q)] & 1u) != ((t[at(Q)] >> 1u) & 1u)", a != b)}
bad = 0
for name, (e, v) in VAL.items():
    one = e.replace("Q", "p"); near = e.replace("Q", "p + vec2i(k % 3, k / 3) - 1"); nine = [sh(v, k) for k in range(9)]; both = np.logical_and.reduce(nine); some = np.logical_or.reduce(nine)
    loop = lambda start, body: "var r = %s; for (var k = 0; k < 9; k++) { %s }" % (start, body.replace("V", near))
    WAY = {"C & V": ("let r = C(p) & (%s);" % one, c & v), "C | V": ("let r = C(p) | (%s);" % one, c | v), "C && V": ("let r = C(p) && (%s);" % one, c & v), "r &= V once": ("var r = C(p); r &= %s;" % one, c & v), "r |= V once": ("var r = C(p); r |= %s;" % one, c | v), "loop r &= V": (loop("true", "r &= V;"), both), "loop r = r & (V)": (loop("true", "r = r & (V);"), both), "loop r = r && (V)": (loop("true", "r = r && (V);"), both), "loop r |= V": (loop("false", "r |= V;"), some), "loop let v; r &= v": (loop("true", "let v = V; r &= v;"), both), "loop r &= select(false, true, V)": (loop("true", "r &= select(false, true, V);"), both)}
    out = []
    for w_, (code, want) in WAY.items():
        m = dev.create_shader_module(code=HEAD.replace("BODY", code)); lay = dev.create_bind_group_layout(entries=[{"binding": 0, "visibility": 4, "buffer": {"type": "read-only-storage"}}, {"binding": 1, "visibility": 4, "buffer": {"type": "storage"}}]); p_ = dev.create_compute_pipeline(layout=dev.create_pipeline_layout(bind_group_layouts=[lay]), compute={"module": m, "entry_point": "main"}); o = dev.create_buffer(size=4 * S * S, usage=U)
        en = dev.create_command_encoder(); q = en.begin_compute_pass(); q.set_pipeline(p_); q.set_bind_group(0, dev.create_bind_group(layout=lay, entries=[{"binding": 0, "resource": {"buffer": bits}}, {"binding": 1, "resource": {"buffer": o}}])); q.dispatch_workgroups(8, 8, 1); q.end(); dev.queue.submit([en.finish()]); g = np.frombuffer(dev.queue.read_buffer(o), np.uint32).reshape(S, S) != 0; n = int((g != want).sum()); bad += n > 0
        n and out.append("%s: %d cells, %s" % (w_, n, "all true" if g.all() else "all false" if not g.any() else "%d true, should be %d" % (g.sum(), want.sum())))
    print("V = %-18s %s" % (name, "all %d spellings right" % len(WAY) if not out else "WRONG " + "; ".join(out)))
print("wrong:", bad)
