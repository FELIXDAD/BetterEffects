"""sim.py bae.exe out: characters of fonts with bitmaps in them, by the program: how many pixels are lit, by font and size"""
import glob, json, os, subprocess, sys
from PIL import Image, ImageDraw
exe, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]); os.makedirs(out, exist_ok=True); env = {**os.environ, "BAE_HOME": os.path.join(out, "home")}
print("fonts here:", " ".join(sorted(os.path.basename(f) for f in glob.glob(r"C:\Windows\Fonts\*") if any(k in f.lower() for k in ("simsun", "msgothic", "mingliu", "gulim", "batang", "msyh", "simhei", "simfang", "simkai", "seguiemj", "msmincho", "yugoth", "malgun")))))
class Bae:
    def __init__(s, f):
        s.p = subprocess.Popen([exe, "mcp", "--create", f], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(os.path.join(out, "mcp.err"), "w"), text=True, encoding="utf-8", env=env); s.n = 0
        s.ask("initialize", {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "sim", "version": "1"}}); s.p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}\n'); s.p.stdin.flush()
    def ask(s, m, p):
        s.n += 1; s.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": s.n, "method": m, "params": p}) + "\n"); s.p.stdin.flush()
        while True:
            x = s.p.stdout.readline()
            if not x: raise SystemExit("BAE ended")
            j = json.loads(x)
            if j.get("id") == s.n: return j.get("result", j)
    def js(s, src): return "".join(c.get("text", "") for c in s.ask("tools/call", {"name": "script_run", "arguments": {"source": src}}).get("content", []))
HAN, LATIN, KANA, HANGUL = "第一篇章宋体", "Chapter 12", "ひらカナ第一", "한글가나"
FONTS = [("SimSun", HAN), ("NSimSun", HAN), ("SimSun-ExtB", HAN), ("MS-Gothic", KANA), ("MS-PGothic", KANA), ("MS-Mincho", KANA), ("MingLiU", HAN), ("PMingLiU", HAN), ("MingLiU-ExtB", HAN), ("Gulim", HANGUL), ("Batang", HANGUL), ("MicrosoftYaHei", HAN), ("SimHei", HAN), ("SegoeUIEmoji", "😀🎬")]
SIZES = [10, 12, 14, 16, 18, 24, 40, 70, 200]
f = os.path.join(out, "sim.bae"); b = Bae(f)
said = b.js("var F = " + json.dumps(FONTS) + ", S = " + json.dumps(SIZES) + ", LATIN = " + json.dumps(LATIN) + r''', o = [];
function text(c, t, font, size) { var l = c.layers.addText(t), p = l.property("ADBE Text Properties").property("ADBE Text Document"), d = p.value; d.font = font; d.fontSize = size; d.applyFill = true; d.fillColor = [1, 1, 1]; p.setValue(d); l.property("ADBE Transform Group").property("ADBE Position").setValue([10, 230]); return p.value.font; }
for (var i = 0; i < F.length; i++) for (var k = 0; k < S.length; k++) for (var n = 0; n < 2; n++) { var c = app.project.items.addComp(F[i][0] + "_" + S[k] + "_" + n, 1300, 300, 1, 1, 25); var is = text(c, n ? LATIN : F[i][1], F[i][0], S[k]); if (!k && !n) o.push(F[i][0] + " is " + is); } o.join("\n")''')
print(json.loads(said)["output"].get("result", said)); b.p.stdin.close(); b.p.wait(); rows = []
for font, t in FONTS:
    line = []; ims = []
    for size in SIZES:
        pair = []
        for n in (0, 1):
            png = os.path.join(out, "f.png"); r = subprocess.run([exe, "render", "-c", f"{font}_{size}_{n}", "--frame", "0", "-o", png, "--json", f], capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
            if size == 70 and n == 0: said70 = r.stdout[-1500:], r.stderr[-600:]
            im = Image.open(png).convert("RGBA"); g = Image.composite(im.convert("L"), Image.new("L", im.size), im.getchannel("A")); pair.append(sum(1 for v in g.getdata() if v > 40)); ims.append(g) if size in (16, 70, 200) else None
        line.append(f"{size}: {pair[0]}/{pair[1]}")
    print(f"{font:15} lit pixels, its script / Latin | " + "  ".join(line), flush=True)
    sheet = Image.new("L", (1300, 300)); [sheet.paste(im.resize((433, 100)), ((i // 2) * 433, (i % 2) * 150)) for i, im in enumerate(ims)]; ImageDraw.Draw(sheet).text((4, 130), font, fill=255); rows.append(sheet)
    if font == "SimSun": print("what the export says of SimSun at 70:", *said70)
o = Image.new("L", (1300, 300 * len(rows))); [o.paste(r, (0, 300 * i)) for i, r in enumerate(rows)]; o.resize((1300, 150 * len(rows))).save(os.path.join(out, "sheet.png"))
