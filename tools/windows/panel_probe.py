"""Real Window > Extensions, two loopback origins, one undo per batch."""
from collections import Counter
import http.server
import json
import os
from pathlib import Path
import shutil
import sys
import threading
import time

from bae_window import until
from panels_remember import ready
from press_keys import press

hits = []


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def do_GET(self):
        hits.append((self.server.server_port, self.path))
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.end_headers()
        self.wfile.write(b"ok")


for port in (39147, 39148):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

out = Path(os.environ["PROBE_RESULTS"])
out.mkdir(exist_ok=True, parents=True)
home = out.parent / "test-profile"
(home / "config").mkdir(exist_ok=True, parents=True)
cases = {"base": "read", "none": "write", "one": "read", "private":"none"}
for mode, access in cases.items():
    folder = home / "plugins" / mode
    folder.mkdir(exist_ok=True, parents=True)
    (folder / "bae-plugin.toml").write_text(f"""schema_version = 1
[plugin]
id = "com.example.probe-{mode}"
name = "Probe {mode}"
version = "1.0.0"
license = "Apache-2.0"
api = "1.1"
host = ">=0.2.12"
[permissions]
project = "{access}"
[[panel]]
id = "test"
name = "Probe {mode}"
page = "index.html"
""")
    (folder / "index.html").write_text(f"""<!doctype html>
<title>{mode}</title><style>body{{background:#222;color:white}}</style>
<pre>Loading {mode}...</pre><script src="probe.js"></script>""")
    shutil.copy("probe.js", folder)

bae, d = ready(os.path.abspath(sys.argv[1]), str(out), home=str(home))
state = {}
try:
    before = len(bae.comps())
    for mode in cases:
        bae.front()
        d.settle()
        d.menu("Window", "Extensions", "Probe " + mode)
        file = out / (mode + ".json")
        if until(file.exists, 16, None):
            time.sleep(.8)
            state[mode] = json.loads(file.read_text())
            print(mode, state[mode], flush=True)
        bae.shot(mode)
        if mode == "none":
            print("Comps before and after the batch:", before, len(bae.comps()), flush=True)
            bae.front()
            press("Ctrl+Z")
            d.settle()
            print("Comps after Ctrl+Z:", len(bae.comps()), flush=True)
            time.sleep(2)
            bae.shot("one-undo")
            assert len(bae.comps()) == before
finally:
    print("Network hits observed on both ports:", sorted(hits), flush=True)
    bae.shot("end")
    bae.process.kill()
    bae.process.wait(20)
    lines = (out / "bae.txt").read_text(encoding="utf-8", errors="ignore").splitlines()
    for line in lines:
        if any(s in line for s in ("probe navigation", "plugins loaded", "com.example.probe", "cannot open its page", "WARN")):
            print(line[-450:])
expected = [(port, "/base/" + api) for port in (39147, 39148) for api in ("image", "fetch")]
expected += [(39147, "/one/" + api) for api in ("image", "fetch")]
assert Counter(hits) == Counter(expected)
assert set(state) == set(cases)
for mode, s in state.items():
    assert s["done"] and s["rtc"] == ["undefined","undefined"], s
    if mode == "private":
        assert "read permission" in s["query"] and "read permission" in s["run"], s
    else:
        assert s["comps"] == before, s
        if mode == "none":
            assert s["after"] == before + 2 and "change" in s, s
        else:
            assert "write permission" in s["run"], s
    if mode in ("none","one"):
        assert {"connect-src","img-src"} <= set(s["blocked"]), s
print("PASS: actual window, query, one undo, notification, no WebRTC, policy and destinations")
