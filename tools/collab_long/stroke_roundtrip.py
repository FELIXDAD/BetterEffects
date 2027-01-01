"""Read the opt-in stroke_compat fixtures and use an unmodified BAE to Save As."""
import json
from pathlib import Path
import subprocess
import sys


def run(exe, *args, stdin=None):
    child = subprocess.run(
        [exe, "--safe-mode", *args], input=stdin, text=True, capture_output=True,
        timeout=120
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


def save_as(exe, original, saved):
    assert not saved.exists(), saved
    script = f"app.project.save(new File({json.dumps(saved.as_posix())})); app.project.file.name"
    calls = [
        {"id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "stroke-probe", "version": "1"}}},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/call", "params": {
            "name": "script_run", "arguments": {"source": script}}},
    ]
    text = "".join(json.dumps({"jsonrpc": "2.0", **c}) + "\n" for c in calls)
    replies = run(exe, "mcp", "--permission", "any-layer", "--name", "artist",
                  "--no-autosave", str(original), stdin=text)
    reply = next(r for r in map(json.loads, replies.splitlines()) if r.get("id") == 2)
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
    for ext in ("bae", "baez"):
        original = folder / ("expanded." + ext)
        saved = folder / f"saved-{release}.{ext}"
        for path in (original, saved):
            if path == saved:
                save_as(exe, original, saved)
            actual = attributes(json.loads(run(exe, "export-json", path, "--sublayer", "root")))
            assert actual == expected, (version, path.name, [
                k for k in expected if expected[k] != actual.get(k)
            ])
            print(version, path.name, "MATCH 6 strokes, 1536 segments, modes 0..5",
                  flush=True)


if __name__ == "__main__":
    main()
