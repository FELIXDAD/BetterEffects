"""Read the opt-in stroke_compat fixtures and use an unmodified BAE to Save As."""
import json
from pathlib import Path
import subprocess
import sys


def run(exe, *args, stdin=None):
    child = subprocess.run(
        [exe, "--safe-mode", *args], input=stdin, text=True, capture_output=True,
        timeout=20
    )
    if child.returncode:
        raise RuntimeError(child.stderr[-800:])
    return child.stdout


def attributes(obj):
    """Compare only the sample effect's named attributes across versions."""
    result = {}
    if isinstance(obj, dict):
        for key, value in obj.items():
            if key.startswith(("param:", "stroke:")) or key == "match_name":
                assert key not in result, key
                result[key] = value
            else:
                result.update(attributes(value))
    elif isinstance(obj, list):
        for value in obj:
            result.update(attributes(value))
    return result


def save_as(exe, original, saved, edit=None):
    assert not saved.exists(), saved
    script = f"app.project.save(new File({json.dumps(saved.as_posix())})); app.project.file.name"
    calls = [
        {"id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "stroke-probe", "version": "1"}}},
        {"method": "notifications/initialized"},
    ]
    if edit:
        calls.extend([
            {"id": 3, "method": "tools/call", "params": {
                "name": "sublayer_set_edit_target", "arguments": {"id": "root"}}},
            {"id": 4, "method": "tools/call", "params": {
                "name": "roto_stroke", "arguments": edit}},
        ])
    calls.append({"id": 2, "method": "tools/call", "params": {
        "name": "script_run", "arguments": {"source": script}}})
    text = "".join(json.dumps({"jsonrpc": "2.0", **c}) + "\n" for c in calls)
    replies = run(exe, "mcp", "--permission", "any-layer", "--name", "artist",
                  "--no-autosave", str(original), stdin=text)
    answers = {r.get("id"): r for r in map(json.loads, replies.splitlines())}
    if edit:
        for i in [3, 4]:
            assert answers[i].get("result", {}).get("isError") is False, answers[i]
    reply = answers[2]
    assert not reply["result"]["isError"], reply
    report = reply["result"]["structuredContent"]["output"]
    assert report.get("error") is None, report
    assert report["result"] == saved.name and saved.is_file(), report


def main():
    exe, release, folder = sys.argv[1:]
    version = run(exe, "--version").strip()
    assert f"0.2.{release}" in version, version
    folder = Path(folder).resolve()
    expected = attributes(json.loads((folder / "expected.json").read_text()))
    required = {"param:0000", "param:50010", "stroke:through",
                *(f"stroke:{i}" for i in range(6))}
    assert required <= expected.keys(), expected.keys()
    fx = (folder / "effect.txt").read_text()
    layer = fx.rsplit("/effects/", 1)[0]
    x = 25 * (int(release) - 13) + 60
    points = [[x, 310], [x+6, 314], [x+12, 316]]
    edit = {"layer": layer, "time": 0, "points": points, "radius": 4,
            "manual": True, "refine": False, "background": False}

    def check(path, continued):
        actual = attributes(json.loads(run(exe, "export-json", path, "--prim", fx)))
        if continued:
            data = actual["param:0000"]["value"]["value"]
            flags = actual["param:50010"]["value"]["value"]
            tail = []
            for start, end in zip([points[0]] + points, points):
                tail.extend([0, 4, *start, *end])
            assert data[-18:] == tail and flags[-3:] == [1, 1, 1]
            del data[-18:]
            del flags[-3:]
        assert actual == expected, (version, path.name, [
            k for k in expected if expected[k] != actual.get(k)
        ])
        print(version, path.name, "MATCH 6 strokes, 1536 segments, modes 0..5",
              "plus 3 manual segments" if continued else "", flush=True)

    errors = 0
    for ext in ("bae", "baez"):
        original = folder / ("expanded." + ext)
        for tag in ("expanded", "saved", "continued"):
            try:
                path = original
                if tag != "expanded":
                    path = folder / f"{tag}-{release}.{ext}"
                    save_as(exe, original, path, edit if tag == "continued" else None)
                check(path, tag == "continued")
            except Exception as exc:
                print("ERROR", version, ext, tag, repr(exc)[:900], flush=True)
                errors += 1
    if release in ("13", "16"):
        try:
            run(exe, "render", folder / "expanded.bae",
                "--comp", layer.split("/layers/")[0], "--frames", "0-0",
                "-f", "png", "-o", folder / f"matte-{release}-####.png")
            print(version, "rendered", flush=True)
        except Exception as exc:
            print("RENDER UNAVAILABLE", version, repr(exc)[:400], flush=True)
    if errors:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
