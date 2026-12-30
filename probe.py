from collections import Counter
import http.server
import subprocess
import sys
import threading
import time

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

result = subprocess.run([sys.argv[1]], text=True, capture_output=True, timeout=70)
time.sleep(0.3)
log = result.stdout
print(log, "observed", sorted(hits), flush=True)
if result.returncode:
    print(result.stderr[-1200:])
result.check_returncode()
expected = [(port, "/base/" + api) for port in (39147, 39148) for api in ("image", "fetch")]
expected += [(39147, "/one/" + api) for api in ("image", "fetch")]
assert Counter(hits) == Counter(expected), "wrong destination set"
for mode in ("none", "one"):
    assert f"{mode} CSP connect-src" in log
    assert f"{mode} CSP img-src" in log
    assert f"{mode} rpc ok" in log
    assert f"{mode} done" in log
    assert f"{mode} rtc undefined undefined" in log
    assert f"{mode} navigation blocked http://127.0.0.1:39148/{mode}/jump" in log
print("PASS: header enforced, bridge reachable, navigation blocked")
