"""Test full and delta updates of two private Linux builds on a loopback release server.

Pass the old and new dist directories, each with a tarball and AppImage. Both
builds must use the same test key and BAE_UPDATE_RELEASES, never a public build.
The new directory must include both signatures and the two signed deltas.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "windows"))
import releases_page as page  # noqa: E402


def one(folder, suffix):
    [file] = folder.glob(f"BAE-*-x86_64-linux.{suffix}")
    return file


def digest(path):
    return hashlib.sha256(path.read_bytes()).digest()


def check(before, after, suffix, delta):
    old, new = one(before, suffix), one(after, suffix)
    image = suffix == "AppImage"
    page.Page.asked.clear()
    page.Page.packages.clear()
    version = page.publish(str(new))
    if not delta:
        page.Page.packages = {k: v for k, v in page.Page.packages.items() if "-from-" not in k}
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        env = dict(os.environ, HOME=work, PREFIX=str(root / "install"), BAE_HOME=str(root / "data"),
                   APPIMAGE_EXTRACT_AND_RUN="1", BAE_LANG="en")
        if image:
            program = root / "My editor.AppImage"
            shutil.copyfile(old, program)
            program.chmod(0o755)
            expected = digest(new)
        else:
            for package, where in ((old, root / "before"), (new, root / "after")):
                where.mkdir()
                subprocess.run(["tar", "-xzf", package, "-C", where, "--strip-components=1"], check=True)
            subprocess.run([root / "before/install.sh"], check=True, env=env)
            program = root / "install/bin/bae"
            expected = digest(root / "after/bae")
        mine = program.parent / "mine.bae"
        mine.write_bytes(b"untouched")
        assert digest(program) != expected
        # The updating program ends before the new one can take its place.
        subprocess.run([program, "update"], check=True, timeout=240, env=env)
        deadline = time.monotonic() + 120
        state = (root / f".{program.name}.update" if image else program.resolve().parent / ".update") / "state.json"
        while time.monotonic() < deadline:
            if state.exists() and json.loads(state.read_text())["phase"] == "good":
                break
            time.sleep(0.25)
        else:
            raise RuntimeError(state.read_text() if state.exists() else f"No update in {state}")
        assert digest(program) == expected
        assert mine.read_bytes() == b"untouched"
        say = subprocess.check_output([program, "--version"], env=env, text=True, timeout=90)
        assert version in say, say
        downloads = page.downloaded()
        assert downloads and ("-from-" in downloads[-1]) == delta, downloads
        print(f"PASS {old.name} -> {new.name} via {downloads[-1]}")


if __name__ == "__main__":
    page.serve()
    for kind in ("tar.gz", "AppImage"):
        for small in (False, True):
            check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), kind, small)
