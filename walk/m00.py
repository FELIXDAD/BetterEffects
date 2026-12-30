# 0 start
import difflib
def js(src):
    said = d.script(src)
    try:
        o = json.loads(said)["output"]
        if o.get("error"): print("   SCRIPT", o["error"])
        return o.get("result")
    except Exception: return "?? " + said[:600]
def tab_of(what="Composition TEXT"):
    for n, l, t, r, b in d.panels.read():
        if n.startswith(what) and n.endswith("Panel Menu"): return l - 18, (t + b) / 2
    raise RuntimeError("no tab: " + str([n[0] for n in d.panels.read() if "Panel Menu" in n[0]]))
d.tab_of = tab_of
def click(x, y): d.hand.click((x, y))
HELP = r"""
function comp() { for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "TEXT") return app.project.item(i); }
function rd(a) { var o = []; for (var i = 0; i < a.length; i++) o.push(Math.round(a[i][0] * 10) / 10 + "," + Math.round(a[i][1] * 10) / 10); return o.join(" "); }
function rect(x, y, w, h) { var s = new Shape(); s.vertices = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]; s.closed = true; return s; }
function L(n) { return comp().layer(n); }
function add(n, x, y, w, h) { var m = L(n).property("ADBE Mask Parade").addProperty("ADBE Mask Atom"); m.property("ADBE Mask Shape").setValue(rect(x, y, w, h)); return m; }
function none() { var c = comp(); for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = false; }
function masks(l) { var o = [], ms = l.property("ADBE Mask Parade"); if (!ms) return "-"; var MODES = {}; for (var k in MaskMode) MODES[MaskMode[k]] = k;
  for (var i = 1; i <= ms.numProperties; i++) { var m = ms.property(i), p = m.property("ADBE Mask Shape"), s = p.value, t = [m.name, MODES[m.maskMode]]; if (m.inverted) t.push("INVERTED"); if (m.locked) t.push("LOCKED"); if (m.rotoBezier) t.push("ROTO"); if (m.selected) t.push("sel");
    t.push((s.closed ? "closed " : "open ") + rd(s.vertices)); var bent = false; for (var k = 0; k < s.vertices.length; k++) if (Math.abs(s.inTangents[k][0]) + Math.abs(s.inTangents[k][1]) + Math.abs(s.outTangents[k][0]) + Math.abs(s.outTangents[k][1]) > .05) bent = true; if (bent) t.push("in " + rd(s.inTangents) + " out " + rd(s.outTangents)); if (s.featherRadii && s.featherRadii.length) t.push("feather points " + s.featherSegLocs.join(",") + " r " + s.featherRadii.join(","));
    var names = ["ADBE Mask Shape", "ADBE Mask Feather", "ADBE Mask Opacity", "ADBE Mask Offset"]; for (k = 0; k < 4; k++) { var q = m.property(names[k]), v = k ? String(q.value) : "", d = ["", "0,0", "100", "0"][k]; if (v != d) t.push(names[k].substr(10) + "=" + v); if (q.numKeys) t.push(names[k].substr(10) + " keys " + q.numKeys); if (q.expression) t.push(names[k].substr(10) + " expr " + q.expression + (q.expressionError ? " ERROR " + q.expressionError : "")); }
    t.push("rgb " + [Math.round(m.color[0] * 255), Math.round(m.color[1] * 255), Math.round(m.color[2] * 255)].join("/")); if (m.maskMotionBlur != MaskMotionBlur.SAME_AS_LAYER) t.push("blur " + (m.maskMotionBlur == MaskMotionBlur.ON ? "ON" : "OFF")); o.push(t.join(" | ")); } return o.join("\n    "); }
function state() { var c = comp(), o = []; for (var i = 1; i <= c.numLayers; i++) { var l = c.layer(i), p = l.property("ADBE Transform Group").property("ADBE Position").value, t = ""; if (l instanceof TextLayer) { t = " text " + String(l.property("ADBE Text Properties").property("ADBE Text Document").value.text).replace(/[\r\n]/g, "/") + " " + l.property("ADBE Text Properties").property("ADBE Text Document").value.fontSize; try { var g = l.property("ADBE Text Properties").property("ADBE Text Path Options"), q = []; for (var k = 1; k <= g.numProperties; k++) q.push(g.property(k).value); if (q[0]) t += " PATH " + q.join(","); } catch (e) {} } o.push(i + " " + l.name + " @" + Math.round(p[0] * 10) / 10 + "," + Math.round(p[1] * 10) / 10 + t + (l.selected ? " SEL" : "") + "\n    " + masks(l)); } return o.join("\n"); }
"""
def st(): return str(js(HELP + "state();"))
SCENE = HELP + r"""
var old = comp(); if (old) old.remove(); var c = app.project.items.addComp("TEXT", 640, 360, 1, 4, 25); c.bgColor = [0, 0, 0];
function style(l, size) { var p = l.property("ADBE Text Properties").property("ADBE Text Document"), v = p.value; v.font = "HiraginoSansGB-W6"; v.fontSize = size; v.applyFill = true; v.fillColor = [1, .85, .2]; p.setValue(v); }
var q = c.layers.addBoxText([400, 100], "段落文字也要能画蒙版，换行以后不能跑。"); q.name = "Box"; style(q, 32); q.property("ADBE Transform Group").property("ADBE Position").setValue([300, 280]);
var t = c.layers.addText("蒙版测试文字"); t.name = "Point"; style(t, 80); t.property("ADBE Transform Group").property("ADBE Position").setValue([60, 160]);
none(); c.openInViewer(); c.time = 0; "made";
"""
def scene(): r = js(SCENE); d.view = None; time.sleep(2.5); return r
def bare(s): return re.sub(r" \| sel\b| SEL$", "", s, flags=re.M)
def diff(a, b): return "\n".join("   " + x for x in difflib.unified_diff(a.splitlines(), b.splitlines(), n=0, lineterm="") if x[:2] not in ("--", "++", "@@")) or "   nothing changed"
def do(what, act, undo=True, pic=None, box=None, wait=1.0):
    a = st()
    try: act()
    except BaseException as e: print("FAILED", what, repr(e)[:400])
    time.sleep(wait); b = st(); print("==", what); print(diff(a, b), flush=True)
    if pic: shot(pic, box or d.box)
    if undo and bare(a) != bare(b):
        press("Ctrl+Z"); time.sleep(.9); c = st()
        if bare(c) == bare(a): print("   undone")
        else: print("   ONE UNDO IS NOT ENOUGH:\n" + diff(bare(a), bare(c)))
    return b
def pick(n): js(HELP + f'none(); L("{n}").selected = true; 1'); time.sleep(.5)
def seen(): return sorted({n[0] for n in d.panels.read() if n[0].endswith("Tool") or " Tool (" in n[0]})

if os.path.exists("/private/tmp/bae-text-mask/bae.log"):
    t0 = time.time()
    while time.time() - t0 < 150 and b"warm-up done" not in open("/private/tmp/bae-text-mask/bae.log", "rb").read(): time.sleep(1)
    print("prepared after %.0f s" % (time.time() - t0))
print("in front, once:", bae.front())
T("place", bae.pid, 0, 30, 1700, 1040); time.sleep(1.5); print("window", bae.window())
print(d.script("app.newProject(); app.project.numItems;")[:200]); time.sleep(1); print("scene", scene()); names = [n[0] for n in d.panels.read()]; print(len(names), names[:60]); shot("start"); d.look(); print(st())
