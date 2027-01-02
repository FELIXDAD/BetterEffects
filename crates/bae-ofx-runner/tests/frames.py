"""Exercise the released editor's Save As, then compare preview against export.

Use this script as OFX_RESAVE in the installed_gain integration test. Set
OFX_PREVIOUS_EDITOR to the released executable and OFX_PROOFS to a clean output
directory. After the test run this script with the current executable as its
only argument. The comparison uses ImageMagick 6 or 7.
"""

import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


def session(executable, project, calls):
    initialize = {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "frame-test", "version": "1"},
    }
    requests = [("initialize", initialize)]
    requests.extend(
        ("tools/call", {"name": method, "arguments": args}) for method, args in calls
    )
    text = "".join(
        json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params}) + "\n"
        for i, (method, params) in enumerate(requests, 1)
    )
    result = subprocess.run(
        [executable, "mcp", "--name", "editor", "--permission", "any-layer", project],
        input=text,
        capture_output=True,
        text=True,
        timeout=180,
    )
    if result.returncode:
        raise RuntimeError(result.stderr[-2000:])
    replies = {
        message["id"]: message
        for line in result.stdout.splitlines()
        if line.startswith("{") and "id" in (message := json.loads(line))
    }
    for i in range(2, len(requests) + 1):
        answer = replies[i].get("result", {})
        if not answer or answer.get("isError"):
            raise RuntimeError(str(replies[i])[:800])
        yield answer


def save_as(src, dst, proofs):
    if dst.exists():
        raise FileExistsError(dst)
    js = (
        "app.project.items.addComp('Edit in 018',64,64,1,1,25);"
        f"app.project.save(new File({json.dumps(str(dst))}));"
        "app.project.file.name"
    )
    shutil.copyfile(src, proofs / "ofx.bae")
    previous = os.environ["OFX_PREVIOUS_EDITOR"]
    (result,) = session(previous, src, [("script_run", {"source": js})])
    if result["structuredContent"]["output"]["result"] != dst.name or not dst.stat().st_size:
        raise RuntimeError("The previous editor did not save its edited project")
    shutil.copyfile(dst, proofs / "ofx-018.bae")


def pixels(path):
    binary = shutil.which("magick") or shutil.which("convert")
    if not binary:
        raise RuntimeError("Install ImageMagick to read PNG pixels")
    data = subprocess.check_output([binary, path, "-depth", "8", "rgba:-"])
    if len(data) != 640 * 360 * 4:
        raise ValueError(f"{path} does not have a full-size RGBA frame")
    return data


def compare(executable, proofs):
    project = proofs / "ofx-018.bae"
    comp = json.loads((proofs / "comp.json").read_text())["path"]
    frames = (0, 15, 30)
    calls = [
        ("render_frame", {"comp": comp, "frame": frame, "scale": 1})
        for frame in frames
    ]
    previews = list(session(executable, project, calls))
    failed = []
    for frame, result, want_red in zip(frames, previews, (51, 115, 204), strict=True):
        image = next(p for p in result["content"] if p["type"] == "image")
        preview = proofs / f"preview-{frame}.png"
        preview.write_bytes(base64.b64decode(image["data"]))
        export = proofs / f"export-{frame}.png"
        subprocess.run(
            [executable, "render", project, "--comp", comp, "--frame", str(frame),
             "--json", "-o", export],
            check=True,
            timeout=120,
        )
        # The editor displays straight-alpha output composited over the black comp.
        a = pixels(preview)
        b = pixels(export)
        worst = max(
            abs(a[i + c] - round(b[i + c] * b[i + 3] / 255))
            for i in range(0, len(b), 4)
            for c in range(3)
        )
        print(f"frame {frame}, preview {list(a[:4])}, export {list(b[:4])}, "
              f"max RGB difference over black {worst}", flush=True)
        if worst > 2 or abs(a[0] - want_red) > 3:
            failed.append(frame)
    if failed:
        raise RuntimeError(f"Unexpected gain or pixel difference at {failed}")


if __name__ == "__main__":
    folder = Path(os.environ["OFX_PROOFS"])
    if len(sys.argv) == 3:
        save_as(Path(sys.argv[1]), Path(sys.argv[2]), folder)
    elif len(sys.argv) == 2:
        compare(sys.argv[1], folder)
    else:
        sys.exit(__doc__)
