"""Generate once on the artifact runner. Clients must use the same bytes."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def call(exe, base, *requests):
    home = base / "isolated"
    home.mkdir(exist_ok=True)
    env = os.environ.copy()
    for key in ("HOME", "BAE_HOME", "TMPDIR", "TMP", "TEMP", "APPDATA", "LOCALAPPDATA", "USERPROFILE", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"):
        env[key] = str(home)
    requests = ({"op": "init", "actor": 0}, *requests, {"op": "quit"})
    data = "".join(json.dumps(q) + "\n" for q in requests).encode()
    proc = subprocess.run([str(exe), "--remote-test"], cwd=home, env=env, input=data,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=1800)
    if proc.returncode:
        # Only show the sanitized Rust assertion line number.
        for line in proc.stderr.splitlines():
            if line.startswith(b"remote assertion at line ") and line.split()[-1].isdigit():
                print(line.decode())
        raise RuntimeError("seed subprocess failed with code %s" % proc.returncode)
    replies = [json.loads(line) for line in proc.stdout.splitlines()]
    assert len(replies) == len(requests) and all(r["ok"] for r in replies)
    return replies[1:-1]


def main():
    exe = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2]).resolve()
    out.mkdir(exist_ok=True, parents=True)
    for mib in ([int(x) for x in sys.argv[3:]] or [0, 335, 1331]):
        name = "seed-%s.bae" % mib
        dest = out / name
        if dest.exists():
            raise FileExistsError(name)
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            base = Path(tmp)
            path = base / name
            result, = call(exe, base, {"op": "seed", "mib": mib, "file": str(path)})
            sha = digest(path)
            _, status = call(exe, base, {"op": "open", "file": str(path)}, {"op": "status"})
            assert digest(path) == sha and status["value"]["nodes"] >= (550 if mib else 120)
            record = dict(name=name, length=path.stat().st_size, sha256=sha, build_us=result["us"],
                          nodes=status["value"]["nodes"], head=status["value"]["head"], seed=result["value"])
            path.rename(dest)
            (out / (name + ".json")).write_text(json.dumps(record, sort_keys=True) + "\n")
            print("seed", mib, record["length"], record["nodes"], record["sha256"], flush=True)


if __name__ == "__main__":
    main()
