// One comp for each thing BAE draws that is not an effect: blend modes, layer styles, masks, mattes,
// adjustment layers, transforms, motion blur, 3D layers with lights, shadows, depth of field and models.
//
// The name of the comp says what it shows. 160 x 120, two seconds of 25 frames; look at 0.5 s.
// Everything is drawn by the script itself, no files. BITS (8, 16, 32) may be set before it runs.
// Returns the comps it made, then a line "FAILED name: why" for each it could not make.
var W = 160, H = 120, made = [], failed = [], BITS = typeof BITS === "undefined" ? 8 : BITS;
app.project.bitsPerChannel = BITS;

function comp(name) { return app.project.items.addComp(name, W, H, 1, 2, 25); }
function scene(name, build) {
  var c = comp(name);
  try { build(c); made.push(name); } catch (e) { failed.push("FAILED " + name + ": " + e.toString()); c.remove(); }
}
function set(group, name, value) { var p = group.property(name); if (!p) throw new Error("no property " + name); p.setValue(value); }
function shape(layer, kind, size, at, color, opacity, sizeName) {
  var g = layer.property("ADBE Root Vectors Group").addProperty("ADBE Vector Group"), v = g.property("ADBE Vectors Group");
  var s = v.addProperty("ADBE Vector Shape - " + kind);
  if (kind === "Star") {
    set(s, "ADBE Vector Star Points", 5); set(s, "ADBE Vector Star Outer Radius", size[0] / 2); set(s, "ADBE Vector Star Inner Radius", size[0] / 5);
  } else set(s, "ADBE Vector " + kind + " Size", size);
  var f = v.addProperty("ADBE Vector Graphic - Fill");
  set(f, "ADBE Vector Fill Color", color); set(f, "ADBE Vector Fill Opacity", opacity);
  set(g.property("ADBE Vector Transform Group"), "ADBE Vector Position", at);
  return g;
}
function text(c, words, size, color, at) {
  var l = c.layers.addText(words), p = l.property("ADBE Text Properties").property("ADBE Text Document"), d = p.value;
  d.fontSize = size; d.fillColor = color; d.applyFill = true; d.applyStroke = false; d.justification = ParagraphJustification.CENTER_JUSTIFY; p.setValue(d);
  l.property("ADBE Transform Group").property("ADBE Position").setValue(at); return l;
}
// Cells of many colours, dark to bright, dull to strong; nothing in the outer 8 pixels.
function cells(name, color) {
  var c = comp(name), l = c.layers.addShape(), x, y, k;
  for (y = 0; y < 6; y++) for (x = 0; x < 8; x++) { k = color(x / 7, y / 5); shape(l, "Rect", [18.5, 17.5], [x * 18 - 63, y * 17.33 - 43.33], k.slice(0, 3), k[3]); }
  return c;
}
var picture = cells("_picture", function (x, y) { return [x, y, (1 - x) * (0.3 + 0.7 * y), 100]; });
var over = cells("_over", function (x, y) { return [1 - y, 0.2 + 0.8 * Math.abs(x - y), x * x, [100, 100, 60, 25][Math.floor(x * 3.99)]]; });

function under(c) { return c.layers.add(picture); }
function star(c) { var l = c.layers.addShape(); l.name = "star"; shape(l, "Star", [92, 92], [-26, 4], [0.2, 0.55, 0.9], 100); shape(l, "Ellipse", [52, 40], [42, -14], [0.9, 0.7, 0.2], 60); return l; }
function each(list, f) { for (var i = 0; i < list.length; i++) f(list[i], i); }
function tr(l) { return l.property("ADBE Transform Group"); }
function path(points, closed) { var s = new Shape(); s.vertices = points; s.closed = closed !== false; return s; }
var square = [[24, 20], [104, 20], [104, 88], [24, 88]], round = path([[100, 34], [140, 70], [100, 106], [60, 70]]);
round.inTangents = [[-22, 0], [0, -20], [22, 0], [0, 20]]; round.outTangents = [[22, 0], [0, 20], [-22, 0], [0, -20]];
function mask(l, form, values) {
  var m = l.property("ADBE Mask Parade").addProperty("ADBE Mask Atom"), k; set(m, "ADBE Mask Shape", form);
  for (k in values) if (k === "mode") m.maskMode = values[k]; else if (k === "inverted") m.inverted = values[k]; else set(m, k, values[k]);
  return m;
}
scene("mask moving", function (c) { var l = under(c), m = mask(l, round, {}).property("ADBE Mask Shape"); m.setValueAtTime(0, round); m.setValueAtTime(1, path(square)); l.motionBlur = c.motionBlur = true; });
scene("motion blur", function (c) { var l = under(c), p = tr(l).property("ADBE Position"); p.setValueAtTime(0, [20, 40]); p.setValueAtTime(1, [150, 80]); tr(l).property("ADBE Rotate Z").setValueAtTime(0, 0); tr(l).property("ADBE Rotate Z").setValueAtTime(1, 180); l.motionBlur = c.motionBlur = true; c.shutterAngle = 360; });
scene("3D layers through each other", function (c) { var a = under(c), b = c.layers.add(over); a.threeDLayer = b.threeDLayer = true; set(tr(a), "ADBE Rotate Y", 40); set(tr(b), "ADBE Rotate Y", -40); });
made.join("|");
