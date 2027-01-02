"""Two real Linux desktops, each with its own local API, share only a scratch project."""
import http.client
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time
import traceback


def require(ok, label):
    if not ok:
        raise RuntimeError(label)


def until(label, fn, seconds=55):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        got = fn()
        if got:
            return got
        time.sleep(.45)
    raise RuntimeError(label)


def msg(method, params, n):
    body = {"jsonrpc": "2.0", "method": method, "params": params}
    if not method.startswith("notifications/"):
        body["id"] = n
    return json.dumps(body).encode()


INIT = {"protocolVersion": "2025-03-26", "capabilities": {},
        "clientInfo": {"name": "folder-test", "version": "1"}}


def tool(source):
    return {"name": "script_run", "arguments": {"source": source}}


def create(path, exe):
    source = ('app.newProject(); app.project.items.addComp("Seed", 100, 100, 1, 1, 25);'
              'app.project.save(new File(' + json.dumps(str(path)) + ')); "saved";')
    data = b"\n".join([msg("initialize", INIT, 1), msg("tools/call", tool(source), 2), b""])
    result = sp.run([exe, "mcp"], input=data, capture_output=True, timeout=60, check=True)
    require(b"saved" in result.stdout and path.is_file() and path.stat().st_size>0, "scratch-project")


class Window:
    def __init__(self, path, exe, home):
        self.p = sp.Popen([exe, path], stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
        self.n, self.session, self.home = 0, None, home

    def endpoint(self):
        require(self.p.poll() is None, "lost-window")
        for f in self.home.rglob("mcp-endpoint.json"):
            try:
                api = json.loads(f.read_bytes())
            except (OSError, ValueError):
                continue
            if api["pid"] == self.p.pid:
                return api

    def start(self):
        self.api = until("no-api", self.endpoint, 75)
        require(re.fullmatch(r"http://127\.0\.0\.1:\d+/mcp", self.api["url"]), "local-only")
        self.request("initialize", INIT)
        self.request("notifications/initialized", {})
        until("visible-window", lambda: sp.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(self.p.pid)],
            capture_output=True, timeout=5).returncode == 0)

    def request(self, method, params):
        require(self.p.poll() is None, "lost-process")
        self.n += 1
        h = {"Authorization": "Bearer " + self.api["token"], "Content-Type": "application/json",
             "Accept": "application/json, text/event-stream"}
        if self.session:
            h["Mcp-Session-Id"] = self.session
        c = http.client.HTTPConnection("127.0.0.1", int(self.api["url"].split(":")[-1].split("/")[0]), timeout=20)
        try:
            c.request("POST", "/mcp", msg(method, params, self.n), headers=h)
            r = c.getresponse()
            self.session = r.getheader("Mcp-Session-Id") or self.session
            raw = r.read()
            require(200 <= r.status < 300, "api-status")
            if raw.strip():
                body = json.loads(raw)["result"]
                require(not body.get("isError"), "script-run")
                return body
        finally:
            c.close()

    def js(self, code):
        result = self.request("tools/call", tool(code))
        if "structuredContent" in result:
            return result["structuredContent"]["output"]["result"]
        return json.loads(result["content"][0]["text"])["output"]["result"]

    def add(self, name):
        made = self.js('app.project.items.addComp("' + name + '", 100, 100, 1, 1, 25).name')
        require(made == name, "edit")

    def check(self, *expected):
        code = ('(function(){var names=[];for(var i=1;i<=app.project.numItems;i++)'
                '{names.push(app.project.item(i).name);}return names.sort().join("|");})();')
        until("convergence", lambda: self.js(code) == "|".join(sorted(expected)))

    def close(self):
        if self.p.poll() is None:
            self.p.terminate()
            try:
                self.p.wait(timeout=6)
            except sp.TimeoutExpired:
                self.p.kill()
                self.p.wait(timeout=6)


def main():
    require(os.getenv("GITHUB_ACTIONS") == "true" and os.getenv("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.getuid() != 0, "disposable-actions-only")
    role, exe, root = sys.argv[1:]
    require(role in ("owner", "peer") and os.getenv("DISPLAY"), "separate-display")
    root = Path(root).resolve(strict=True)
    path = root / "Project.bae"
    home = root / role
    (home / "config").mkdir(parents=True)
    prefs = {"kind": "bae-preferences", "version": 1, "data": {
        "agent.mcp_endpoint": True, "appearance.language": "en",
        "startup_repair.enable_home_screen": False, "updates.check_automatically": False,
        "previews.cache_frames_when_idle": False, "memory_cpu.performance_level_asked": True}}
    (home / "config/preferences.json").write_text(json.dumps(prefs))
    os.environ.update(HOME=str(home), BAE_HOME=str(home), BAE_GPU_VALIDATION="0", BAE_LANG="en")
    if role == "owner":
        create(path, exe)
    else:
        until("owner-start", (root / "online").exists, 175)
    w = Window(path, exe, home)
    try:
        w.start()
        w.check("Seed")
        if role == "owner":
            (root / "online").touch(exist_ok=False)
            until("peer-start", (root / "joined").exists, 110)
            w.add("West")
            w.check("Seed", "West", "East")
            w.add("Return")
            until("peer-convergence", (root / "converged").exists)
            w.check("Seed", "West", "East", "Return")
        else:
            (root / "joined").touch(exist_ok=False)
            w.check("Seed", "West")
            w.add("East")
            w.check("Seed", "West", "East", "Return")
            (root / "converged").touch(exist_ok=False)
        print("PASS", role, "saw all four compositions in the original window", flush=True)
    finally:
        w.close()


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        print("FAIL", type(exc).__name__, [(f.name, f.lineno) for f in traceback.extract_tb(exc.__traceback__)])
        sys.exit(1)
