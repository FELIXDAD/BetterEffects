"""Use the unmodified release compatibility suite on the same packages as the UI walk."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys

assert os.environ.get("GITHUB_ACTIONS") == "true"
folder = Path(os.environ["RUNNER_TEMP"]) / "beta-test"
new, old = json.loads((folder / "paths.json").read_text())
assert Path(new).is_relative_to(folder / "new")
assert Path(old).is_relative_to(folder / "old")
sp.run([sys.executable, "-u", "tools/versions/versions.py", "check", new, old,
        "--out", str(folder / "compat")], check=True)
