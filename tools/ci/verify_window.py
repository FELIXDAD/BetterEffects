"""Isolated package directories. The native test inputs go only through BAE's own actions."""
from contextlib import nullcontext
import os
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, "tools/market")
from check import run

windows = sys.platform == "win32"
exe = Path("target/debug/bae" + (".exe" if windows else "")).resolve()
scratch = Path(os.environ["CAPTURE_DIR"])
examples = scratch.parent / "examples"
subprocess.run([sys.executable, "plugins/examples/data/make.py", examples], check=True)

guard = nullcontext()
if sys.platform == "darwin":
    import mac_guard
    guard = mac_guard.ours()

with guard:
    cases = [("en", "1.0"), ("zh", "1.0"), ("en", "1.5"), ("zh", "1.5")] if windows else [("zh", "1.0")]
    for lang, scale in cases:
        tag = f"{lang}-{scale}"
        home = scratch.parent / ("home-" + tag)
        home.mkdir()
        images = scratch / tag
        images.mkdir(parents=True)
        for folder in sorted(examples.iterdir()):
            if folder.name != "agent-skill":
                code, info = run(exe, home, "install", str(folder))
                if code:
                    raise RuntimeError(f"{folder.name}: {info}")
        env = dict(os.environ, BAE_LANG=lang, BAE_HOME=str(home), CAPTURE_DIR=str(images), DATA_ZOOM=scale)
        with (images / "frames.log").open("wb") as file:
            finished = subprocess.run([exe], env=env, stdout=file, stderr=subprocess.STDOUT, timeout=160)
        log = (images / "frames.log").read_text(encoding="utf-8", errors="replace")
        print(tag, log[-1500:], flush=True)
        assert not finished.returncode and len(list(images.glob("frame-*.png"))) == 6
