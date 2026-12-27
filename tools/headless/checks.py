#!/usr/bin/env python3
"""What the package of the version without a window must do before it is published.

    checks.py <BAE-CLI-….zip> [--full <bae of the same release>] [--plugin <match name>]... [--fast]

Unpacks it into a new folder and runs it with a new home: a computer that never had BAE. With
`--full`, everything agents do is compared with the full version (tools/tiny/compare.py), and
its start and rendering are measured against it (speed.py; not with `--fast`). `--plugin`: an After
Effects plug-in installed here. One line for each check; ends with 1 when one of them fails."""
import argparse, json, os, re, subprocess, sys, tempfile, zipfile, zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "tools/ci"))
import system_libraries

ROOT = HERE.parents[1]
WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
EXE = ".exe" if WINDOWS else ""

SCENE = """(function () {
    var c = app.project.items.addComp("Main", 320, 180, 1, 1, 24);
    var a = c.layers.addSolid([0.8, 0.3, 0.1], "Blurred", 160, 90, 1, 1);
    var b = a.property("ADBE Effect Parade").addProperty("ADBE Gaussian Blur 2");
    b.property(1).setValueAtTime(0, 2); b.property(1).setValueAtTime(1, 22);
    a.property("ADBE Transform Group").property("ADBE Position").setValueAtTime(0, [60, 90]);
    a.property("ADBE Transform Group").property("ADBE Position").setValueAtTime(1, [260, 90]);
    var t = c.layers.addText("Agent"), g = t.property("ADBE Transform Group");
    g.property("ADBE Rotate Z").expression = 'thisComp.layer("Blurred").effect("Gaussian Blur")("Blurriness") * 2';
    g.property("ADBE Opacity").expression = '50 + thisComp.layer("Blurred").effect("高斯模糊")("模糊度")';
    var r = g.property("ADBE Rotate Z"), o = g.property("ADBE Opacity");
    var w = ["Chinese 你好世界", "Same □□□□"];
    for (var i = 0; i < 2; i++) {
        var d = app.project.items.addComp(w[i].split(" ")[0], 320, 180, 1, 1, 24);
        d.bgColor = [0, 0, 0];
        for (var k = 0; k < 4; k++) {
            var l = d.layers.addText(w[i].split(" ")[1].charAt(k)), s = l.property("ADBE Text Properties").property("ADBE Text Document"), v = s.value;
            v.fontSize = 60; v.fillColor = [1, 1, 1]; v.applyFill = true; v.applyStroke = false; s.setValue(v);
            l.property("ADBE Transform Group").property("ADBE Position").setValue([20 + 75 * k, 110]);
        }
    }
    return [r.valueAtTime(0.5, false), r.expressionError, o.valueAtTime(0.5, false), o.expressionError];
}())"""
AGAIN = """(function () {
    var c = null, t;
    for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "Main") c = app.project.item(i);
    t = c.layer(1).property("ADBE Transform Group").property("ADBE Rotate Z");
    return [c.numLayers, c.layer(2).property("ADBE Effect Parade").numProperties, t.valueAtTime(0.5, false), t.expressionError];
}())"""


def pixels(file):
    """Width, height and the RGB(A) rows of an 8-bit PNG."""
    data, place, packed = Path(file).read_bytes(), 8, b""
    while place < len(data):
        size, kind = int.from_bytes(data[place:place + 4], "big"), data[place + 4:place + 8]
        body = data[place + 8:place + 8 + size]
        if kind == b"IHDR": width, height, bits, color = int.from_bytes(body[:4], "big"), int.from_bytes(body[4:8], "big"), body[8], body[9]
        if kind == b"IDAT": packed += body
        place += 12 + size
    if bits != 8 or color not in (2, 6): raise ValueError(f"{file}: {bits} bits, kind {color}")
    n = 3 if color == 2 else 4
    raw, rows, before = zlib.decompress(packed), [], bytearray(width * n)
    for y in range(height):
        start = y * (width * n + 1)
        how, row = raw[start], bytearray(raw[start + 1:start + 1 + width * n])
        for x in range(width * n):
            a, b, c = row[x - n] if x >= n else 0, before[x], before[x - n] if x >= n else 0
            if how == 1: add = a
            elif how == 2: add = b
            elif how == 3: add = (a + b) // 2
            elif how == 4:
                p = a + b - c; pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                add = a if pa <= pb and pa <= pc else b if pb <= pc else c
            else: add = 0
            row[x] = (row[x] + add) & 255
        rows.append(row); before = row
    return width, height, n, rows


def apart(one, two):
    """Mean difference of two pictures' colours, of 255."""
    (w, h, n, a), (w2, h2, m, b) = pixels(one), pixels(two)
    if (w, h) != (w2, h2): raise ValueError(f"{w}x{h} and {w2}x{h2}")
    return sum(abs(p[x * n + i] - q[x * m + i]) for p, q in zip(a, b) for x in range(w) for i in range(3)) / (3 * w * h)


class Package:
    def __init__(self, archive, folder):
        # (A folder as users have them: spaces, Chinese.)
        self.archive, self.place = Path(archive), Path(folder).resolve() / "BAE 无头版"
        with zipfile.ZipFile(archive) as z:
            for info in z.infolist():
                to = z.extract(info, self.place)
                if info.external_attr >> 16: os.chmod(to, info.external_attr >> 16)
        self.root = self.place / "BAE-CLI"
        self.program, self.helper = self.root / f"bae-cli{EXE}", self.root / f"bae-aex-runner{EXE}"
        self.work = Path(folder).resolve() / "work"
        self.work.mkdir()

    def environment(self, home, lang="en"):
        """Nothing of BAE, whoever uses this computer."""
        home.mkdir(exist_ok=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("BAE_", "RUST_"))}
        env.update(HOME=str(home), USERPROFILE=str(home), APPDATA=str(home / "AppData/Roaming"), LOCALAPPDATA=str(home / "AppData/Local"), BAE_LANG=lang)
        return env

    def run(self, home, *args, program=None, data=b"", most=300):
        p = subprocess.run([str(program or self.program), *map(str, args)], env=self.environment(home), cwd=self.work, input=data, capture_output=True, timeout=most)
        if p.returncode: raise ValueError(f"{args[0]} ended with {p.returncode}: {p.stderr.decode('utf-8', 'replace')[-400:]}")
        return p.stdout.decode("utf-8", "replace")

    def scripts(self, home, project, *sources, options=()):
        first = [{"id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "checks", "version": "1"}}},
                 {"method": "notifications/initialized"}]
        calls = [{"id": n, "method": "tools/call", "params": {"name": "script_run", "arguments": {"source": s}}} for n, s in enumerate(sources, 1)]
        data = "".join(json.dumps({"jsonrpc": "2.0", **m}) + "\n" for m in first + calls).encode()
        said = {m.get("id"): m for m in map(json.loads, self.run(home, *options, "mcp", project, "--create", "--permission", "any-layer", data=data).splitlines())}
        found = []
        for n in range(1, len(sources) + 1):
            answer = said[n]["result"]["structuredContent"]["output"]
            if answer.get("error"): raise ValueError(answer["error"])
            found.append(answer["result"])
        return found


def check(package, options):
    home, work = package.work / "home", package.work
    shared = {}

    def contents():
        lacks = [n for n in ("LICENSE", "README.md", "ThirdPartyNotices/FFmpeg.txt", "ThirdPartyNotices/ufbx.txt") if not (package.root / n).is_file()]
        if WINDOWS and len(list((package.root / "shaders").rglob("*.dxbc"))) < 100: lacks.append("compiled shaders")
        if lacks: raise ValueError(f"lacks {', '.join(lacks)}")
        version = re.search(r"BAE-CLI-(\d+\.\d+\.\d+)-", package.archive.name)[1]
        said = package.run(home, "--version").strip()
        if version not in said: raise ValueError(f"the file is {version}, the program says {said}")
        return f"{said}, {package.archive.stat().st_size / 1e6:.1f} MB"

    def libraries():
        lacks = {p.name: system_libraries.missing(p) for p in (package.program, package.helper)}
        if any(lacks.values()): raise ValueError("a new computer does not have " + "; ".join(f"{', '.join(l)} ({p})" for p, l in lacks.items() if l))
        return "only what comes with the system"

    def signature():
        for program in (package.program, package.helper):
            p = subprocess.run(["codesign", "--verify", "--deep", "--strict", str(program)], capture_output=True, text=True)
            if p.returncode: raise ValueError(p.stderr.strip())
        return "codesign --verify --deep --strict"

    def first_start():
        said = package.run(home, "gpu-info").strip().splitlines()
        return f"a home without any file; {said[0]}" if said else "gpu-info says nothing"

    def expressions():
        shared["project"] = work / "scene.bae"
        turn, e1, opacity, e2 = package.scripts(home, shared["project"], SCENE)[0]
        if e1 or e2 or abs(turn - 24) > 1e-6 or abs(opacity - 62) > 1e-6: raise ValueError(f"{turn} (24) {e1} {opacity} (62) {e2}")
        return "English and Chinese names"

    def aep():
        to = work / "again.aep"
        package.scripts(home, shared["project"], f"String(app.project.save(new File({json.dumps(to.as_posix())})))")
        package.run(home, "mcp", work / "from.bae", "--create", "--from", to)
        found = package.scripts(home, work / "from.bae", AGAIN)[0]
        if found[:3] != [2, 1, 24] or found[3]: raise ValueError(f"after .aep: {found}")
        return "layers, effect, keyframes and expression came back"

    def render(project, comp, frame, to, *more, before=()):
        package.run(home, *before, "render", project, "-c", comp, "--frame", str(frame), "-o", to, *more)
        return to

    def fonts():
        words, boxes = render(shared["project"], "Chinese", 0, work / "words.png"), render(shared["project"], "Same", 0, work / "boxes.png")
        width, height, n, rows = pixels(words)
        parts = [bytes(row[x * n] for row in rows for x in range(k * 75 + 15, k * 75 + 85)) for k in range(4)]
        ink = [sum(p) / 255 for p in parts]
        # Four signs that are there and are four different ones: not the box for what a font lacks.
        if min(ink) < 100 or len(set(parts)) < 4 or apart(words, boxes) < 1: raise ValueError(f"ink {ink}, {len(set(parts))} different signs")
        return "four Chinese signs, four different pictures"

    def movies():
        said = []
        direct = render(shared["project"], "Main", 12, work / "direct.png")
        for format, name in (("h264", "a.mp4"), ("hevc", "b.mp4"), ("prores422", "c.mov")):
            movie = work / name
            package.run(home, "render", shared["project"], "-c", "Main", "--frames", "all", "-f", format, "-o", movie)
            film = work / f"{name}.bae"
            source = f"""var i = app.project.importFile(new ImportOptions(new File({json.dumps(movie.as_posix())})));
                var c = app.project.items.addComp("Film", i.width, i.height, 1, i.duration, 24); c.layers.add(i); [i.width, i.height, i.duration]"""
            size = package.scripts(home, film, source)[0]
            off = apart(direct, render(film, "Film", 12, work / f"{name}.png"))
            if size[:2] != [320, 180] or abs(size[2] - 1) > 0.05 or off > 4: raise ValueError(f"{format}: {size}, {off:.1f} of 255 off")
            said.append(f"{format} {off:.2f}")
        return "read again, mean difference of 255: " + ", ".join(said)

    def plugins():
        said = []
        for name in options.plugin:
            project = work / f"plugin {len(said)}.bae"
            source = f"""var c = app.project.items.addComp("P", 320, 180, 1, 1, 24), l = c.layers.addSolid([0.8, 0.3, 0.1], "S", 120, 60, 1, 1);
                l.property("ADBE Effect Parade").addProperty({json.dumps(name)}).name"""
            shown = package.scripts(home, project, source)[0]
            with_it = render(project, "P", 0, work / "with.png")
            package.scripts(home, project, 'app.project.item(1).layer(1).property("ADBE Effect Parade").property(1).enabled = false; 1')
            off = apart(with_it, render(project, "P", 0, work / "without.png"))
            if off < 0.05: raise ValueError(f"{name} changes nothing")
            said.append(f"{shown} ({off:.1f} of 255)")
        return ", ".join(said)

    def tool(*command):
        p = subprocess.run([sys.executable, *map(str, command)], cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
        (package.archive.parent / f"{Path(command[0]).stem}.md").write_text(p.stdout + p.stderr, "utf-8")
        return p

    def same():
        p = tool(ROOT / "tools/tiny/compare.py", "--live", options.full, package.program)
        if p.returncode: raise ValueError(p.stdout[-600:] + p.stderr[-300:])
        return re.search(r"\|agent 常做的事\|(\d+)\|", p.stdout)[1] + " things agents do, the command line, MCP tools, scripts and effects"

    def fast():
        p = tool(HERE / "speed.py", options.full, package.program)
        if p.returncode: raise ValueError(p.stdout.strip().splitlines()[-1])
        return "start, commands, scripts, reading, rendering, export"

    steps = [("the package is whole", contents), ("no library is missing", libraries)]
    if MAC: steps.append(("the signature holds", signature))
    steps += [("starts where BAE never was", first_start), ("expressions with effects' parameters", expressions), (".aep there and back", aep),
              ("Chinese fonts", fonts), ("three kinds of movies", movies)]
    if options.plugin: steps.append(("After Effects plug-ins", plugins))
    if options.full: steps.append(("the same as the full version", same))
    if options.full and not options.fast: steps.append(("not slower than the full version", fast))
    bad = 0
    for name, step in steps:
        try: said, ok = step(), True
        except Exception as error: said, ok = f"{type(error).__name__}: {error}", False
        bad += not ok
        print(f"| {name} | {'ok' if ok else '**FAILED**'} | {said} |", flush=True)
    return bad


def main():
    a = argparse.ArgumentParser()
    a.add_argument("package", type=Path)
    a.add_argument("--full", type=Path)
    a.add_argument("--plugin", action="append", default=[])
    a.add_argument("--fast", action="store_true")
    a = a.parse_args()
    if a.full: a.full = a.full.resolve(strict=True)
    print("| check | | |\n|---|---|---|")
    with tempfile.TemporaryDirectory() as folder:
        return bool(check(Package(a.package.resolve(strict=True), folder), a))


if __name__ == "__main__":
    sys.exit(main())
