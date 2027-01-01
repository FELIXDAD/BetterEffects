"""Render market skins with the released host. Never copy a contributor's preview."""
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path


def screenshot(bae, home, key, work):
    bmp, jpg = work / "frame.bmp", work / "frame.jpg"
    allowed = {"PATH", "TEMP", "TMP", "TMPDIR", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT"}
    env = {k: v for k, v in os.environ.items() if k.upper() in allowed}
    env.update(BAE_HOME=str(home), BAE_LANG="zh", BAE_SMOKE_DEMO="1", BAE_SMOKE_SIZE="1280x720",
               BAE_SMOKE_FIXED_TIME="1", BAE_SMOKE_SCALE="1", BAE_SMOKE_SKIN=key,
               BAE_SMOKE_SCREENSHOT=str(bmp))
    subprocess.run([bae, "--headless", "--smoke-test", "30"], cwd=work, env=env, check=True,
                   timeout=180, capture_output=True)
    with bmp.open("rb") as stream:
        header = stream.read(54)
    if (header[:2] != b"BM" or struct.unpack_from("<iiHH", header, 18) != (1280, -720, 1, 32)
            or bmp.stat().st_size != 54 + 4 * 1280 * 720):
        raise ValueError("the host did not produce a full 1280 x 720 frame")
    if sys.platform == "darwin":
        command = ["/usr/bin/sips", "-s", "format", "jpeg", "-s", "formatOptions", "88",
                   str(bmp), "--out", str(jpg)]
    elif sys.platform == "win32":
        command = ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                   "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Drawing; "
                   "$image=[Drawing.Image]::FromFile($env:BAE_SMOKE_SCREENSHOT); "
                   "try {$image.Save([IO.Path]::ChangeExtension($env:BAE_SMOKE_SCREENSHOT,'jpg'),"
                   "[Drawing.Imaging.ImageFormat]::Jpeg)} finally {$image.Dispose()}"]
    else:
        raise ValueError("render market previews on a Windows or macOS runner")
    subprocess.run(command, cwd=work, env=env, check=True, timeout=30, capture_output=True)
    return checked_jpeg(jpg)


def checked_jpeg(jpg):
    data = jpg.read_bytes()
    if not data.startswith(b"\xff\xd8") or not data.endswith(b"\xff\xd9") or len(data) > 400_000:
        raise ValueError("the host preview is invalid or exceeds 400 KB")
    return data


def listed_as_skin(entry):
    return entry.get("kind") == "skin" or any(s.split("/")[0] == "skin" for s in entry.get("shelves", []))


def review(root, *preview):
    tool = os.environ.get("BAE_SKIN_REVIEW")
    if not tool:
        raise ValueError("the market workflow must supply the trusted skin reviewer")
    result = subprocess.run([Path(tool).resolve(), "review-skin", root.resolve(), *preview],
                            cwd=root.parent, timeout=90, capture_output=True)
    if result.returncode:
        raise ValueError(result.stderr.decode("utf-8", "replace")[-600:] or "skin review failed")


def generate(bae, home, entry, info, out):
    """Only screenshots made in fresh folders can reach the publisher's artifact."""
    root = home / "plugins" / info["id"] / info["version"]
    listed = listed_as_skin(entry)
    if not listed and not root.is_dir():
        return
    import tomllib
    with (root / "bae-plugin.toml").open("rb") as source:
        skins = tomllib.load(source).get("skin", [])
    if not skins and not listed:
        return
    if not skins or not listed or info.get("level") != "content" or info.get("asks"):
        raise ValueError("a skin must be listed as such and contain no executable code or permissions")
    fingerprint = info["fingerprint"]
    if not re.fullmatch("[0-9a-f]{64}", fingerprint):
        raise ValueError("invalid skin fingerprint")
    review(root)
    motion = "skin/motion" in entry.get("shelves", []) or (
        entry.get("kind") == "skin" and entry.get("category") == "motion")
    out.mkdir(parents=True, exist_ok=True)
    images = []
    for skin in skins:
        key = f"market:{info['id']}/{skin['id']}"
        with tempfile.TemporaryDirectory() as folder:
            data = screenshot(bae, home, "adobe" if motion else key, Path(folder))
            if motion:
                frame = Path(folder) / "frame.jpg"
                review(root, skin["id"], frame)
                data = checked_jpeg(frame)
        digest = hashlib.sha256(data).hexdigest()
        name = f"{digest}.jpg"
        path = out / name
        if not path.exists():
            with path.open("xb") as target:
                target.write(data)
        images.append({"url": f"pictures/{name}", "size": len(data), "sha256": digest})
    receipt = dict(id=info["id"], version=info["version"], fingerprint=fingerprint, images=images)
    with (out / f"{fingerprint}.json").open("x", encoding="utf-8") as file:
        json.dump(receipt, file, indent=2)


if __name__ == "__main__":
    # Only pull requests listing a skin need the optional Rust tool.
    needed = any(listed_as_skin(json.loads(Path(arg).read_text("utf-8"))) for arg in sys.argv[1:])
    print("yes" if needed else "no")
