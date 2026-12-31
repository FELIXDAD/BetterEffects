"""One real BAE subprocess per participant. No socket listener on the client."""
import argparse
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import shutil
import queue
import re
import subprocess
import sys
import threading
import time
from guard import Watch, isolated, log, only_ours, preferences, preflight, windows_home
from seeds import digest


def canonical(obj):
    return json.dumps(obj, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode()


def fingerprint(obj):
    return hashlib.sha256(canonical(obj)).hexdigest()


def manifest(file):
    # Per-sublayer root order, then one entry per path including the full
    # spec, attributes, keyframes, references and sibling order.
    result = {}
    with file.open("rb") as f:
        for line in f:
            entry = json.loads(line)
            tag = fingerprint(entry[:2] + [len(entry)])
            if tag in result:
                raise RuntimeError("duplicate item")
            result[tag] = fingerprint(entry)
    if not result:
        raise RuntimeError("empty export")
    return result


def compare(files):
    first, *rest = [json.loads(p.read_bytes()) for p in files]
    if not rest:
        raise RuntimeError("missing peer")
    for other in rest:
        if first.keys() != other.keys():
            raise RuntimeError("missing version")
        for version in first:
            a, b = first[version], other[version]
            missing = set(a).symmetric_difference(b)
            changed = sum(a[x] != b[x] for x in a.keys() & b.keys())
            log("compare", version=version, total=len(a), unmatched=len(missing), changed=changed)
            if missing or changed:
                raise RuntimeError("different stage")
    log("match", participants=len(files), fingerprint=fingerprint(first))


def read_link(file):
    link = json.loads(file.read_bytes())
    host, port = link["address"].rsplit(":", 1)
    ip = ipaddress.ip_address(host)
    if not (ip.is_loopback or ip in ipaddress.ip_network("100.64.0.0/10")):
        raise RuntimeError("not a private transport")
    if not (1024 < int(port) < 65536) or len(link["token"]) < 24:
        raise RuntimeError("bad connection file")
    return {"address": link["address"], "token": link["token"]}


class Client:
    def __init__(self, a):
        self.a = a
        self.actor = {"milan": 0, "windows": 1, "us": 2}[a.role]
        self.q = queue.Queue()
        self.base = a.output.resolve()
        self.base.mkdir(mode=0o700, parents=True, exist_ok=False)
        preflight(a.role, self.base)
        self.before = preferences()
        env = isolated(self.base / "sandbox")
        if a.mode in ("mini", "team"):
            env["BAE_TEST_MINI"] = "1"
        self.p = subprocess.Popen([str(a.bae.resolve(strict=True)), "--remote-test"],
                                  cwd=self.base, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.watch = Watch(self.p, a.role, self.base, a.mib == 1331)
        log("owned", role=a.role, pid=self.p.pid)
        def lines():
            for line in self.p.stdout:
                self.q.put(line)
            self.q.put(None)
        def errors():
            for line in self.p.stderr:
                if re.fullmatch(rb"remote assertion at line [0-9]+", line.strip()):
                    log("assertion", line=int(line.split()[-1]))
        threading.Thread(target=lines, daemon=True).start()
        threading.Thread(target=errors, daemon=True).start()
        self.max_edit = 0

    def send(self, op, **args):
        self.p.stdin.write(canonical(dict(args, op=op)) + b"\n")
        self.p.stdin.flush()
        line = self.q.get(timeout=600 if op in ("history", "dump", "open") else 120)
        if line is None:
            raise RuntimeError("BAE exited during " + op)
        r = json.loads(line)
        if not r["ok"]:
            raise RuntimeError("BAE rejected " + op)
        if op in ("edit", "step", "mark", "offline", "online", "hour", "checkpoint"):
            self.max_edit = max(self.max_edit, r["us"])
        if op not in ("status", "step", "mark", "edit"):
            log(op, us=r["us"])
        return r["value"]

    def close(self):
        try:
            if self.p.poll() is None:
                self.send("quit")
                self.p.wait(12)
        finally:
            only_ours(self.p)
            self.watch.close()
            if self.before != preferences():
                raise RuntimeError("user settings changed")
            if self.p.returncode:
                raise RuntimeError("nonzero BAE exit")

    def status(self):
        r = self.send("status")
        if r["errors"]:
            raise RuntimeError("document reported sync errors")
        return r

    def until(self, condition, limit, label, stable=0):
        start = time.monotonic()
        report = 10
        since = None
        while time.monotonic() - start < limit:
            s = self.status()
            elapsed = time.monotonic() - start
            if condition(s):
                if since is None:
                    since = elapsed
                if elapsed - since >= stable:
                    return s
            else:
                since = None
            if elapsed >= report:
                log("waiting", phase=label, elapsed=round(elapsed, 2), online=s["online"],
                    confirmed=s["confirmed"], nodes=s["nodes"], peak_us=s["peak_us"])
                report += 30
            time.sleep(.15)
        raise RuntimeError("deadline " + label)

    def verify_file(self):
        file = self.a.seed.resolve(strict=True)
        record = json.loads(self.a.meta.read_bytes())
        if file.stat().st_size != record["length"] or digest(file) != record["sha256"]:
            raise RuntimeError("seed mismatch")
        if record["name"] != "seed-%d.bae" % self.a.mib:
            raise RuntimeError("wrong seed")
        self.send("open", file=str(file))
        status = self.status()
        if status["nodes"] != record["nodes"] or status["head"] != record["head"]:
            raise RuntimeError("seed contents differ")
        log("verified", length=record["length"], checksum=record["sha256"], nodes=record["nodes"])

    def start(self):
        a = self.a
        self.send("init", actor=self.actor)
        if a.mode == "verify":
            self.verify_file()
            return
        meta = json.loads(a.meta.read_bytes())
        if meta["name"] != "seed-%d.bae" % a.mib:
            raise RuntimeError("metadata mismatch")
        if self.actor == 0:
            self.verify_file()
            if a.mode in ("join", "trim"):
                for i in range(3):
                    self.send("checkpoint", name="probe-%d" % i)
            if a.mode == "trim":
                self.send("hour")
        link = read_link(a.server)
        t = time.monotonic()
        self.send("join" if self.actor else "share", room=a.room, **link)
        def joined(s):
            if not s["online"] or s["nodes"] != meta["nodes"]:
                return False
            if a.mode in ("join", "trim"):
                return (s["head"] == meta["head"] and s["versions"] >= 3
                        and (a.mode != "trim" or s["hour"]))
            # A ready marker may already be present, so the exact head
            # belongs to the isolated join case only.
            return True
        status = self.until(joined, a.timeout, "join")
        log("content", elapsed_ms=round(1000*(time.monotonic()-t)), nodes=status["nodes"],
            peak_us=status["peak_us"], head=fingerprint(status["head"]))
        status = self.until(lambda s: joined(s) and s["confirmed"], a.timeout, "durable", .4)
        log("confirmed", elapsed_ms=round(1000*(time.monotonic()-t)), peak_us=status["peak_us"])
        if a.mode in ("join", "trim"):
            # Keep the publisher attached until another participant is here.
            if self.actor == 0 and a.hold:
                self.until(lambda s: (self.base / "RELEASE").exists(), a.timeout, "release")
        else:
            self.work()
        self.export()

    def work(self):
        a = self.a
        control = a.mode == "work"
        n = 720 if control else 6
        self.send("mark", value="ready")
        if self.actor == 0:
            self.until(lambda s: s["ping"][:a.count] == ["ready"]*a.count, 240, "peers")
            epoch = time.time() + (12 if control else 4)
            self.send("mark", value="start/%.6f" % epoch)
        else:
            s = self.until(lambda s: (s["ping"][0] or "").startswith("start/"), 240, "start")
            epoch = float(s["ping"][0].split("/")[1])
        if time.time() >= epoch:
            raise RuntimeError("start marker too late")
        while time.time() < epoch:
            time.sleep(.025)
        t = time.monotonic()
        cuts = {60: 5, 130: 60, 230: 300} if control else ({2: 5} if a.mode=="mini" else {})
        pause, resume = (580,630) if control else (3,5)
        stride = 1 if control else (2 if a.mode=="mini" else 1)
        seen = set()
        for k in range(1, n+1):
            if self.actor == 0 and k in cuts:
                request = a.relay_state / "cut"
                tmp = request.with_suffix(".request")
                tmp.write_text(str(cuts[k]))
                tmp.replace(request)
                log("request_cut", seconds=cuts[k], k=k)
            if self.actor == 1 and k in (pause, resume):
                self.send("offline" if k == pause else "online")
            if a.mode == "team":
                self.send("edit", k=k)
            else:
                self.send("step", k=k, n=n)
            if self.actor == 0 and k in (n//3, 2*n//3, n):
                self.send("checkpoint", name="probe-%d" % k)
            if k in (1, 2, 4, 10, 56, 61, 76, 125, 195, 220, 540, 581, 645, 700):
                self.send("mark", value="at/%d/%d" % (k,time.time_ns()))
            if k % 60 == 0:
                log("edited", k=k, elapsed=round(time.monotonic()-t, 2))
            while time.monotonic() < t+k*stride:
                s = self.status()
                for j, v in enumerate(s["ping"][:a.count]):
                    if j != self.actor and v and v.startswith("at/") and (j,v) not in seen:
                        seen.add((j,v))
                        _, step, sent = v.split("/")
                        log("observed", peer=j, k=int(step), wall_ms=(time.time_ns()-int(sent))//1_000_000)
                time.sleep(.11)
        log("work_end", steps=n, elapsed_s=round(time.monotonic()-t,2), observations=len(seen))
        self.send("mark", value="done")
        self.until(lambda s: s["ping"][:a.count] == ["done"]*a.count and s["versions"]==3
                   and s["online"] and s["confirmed"], 600, "editing", 4)
        self.send("check", k=n, n=0 if a.mode=="team" else n, actors=a.count)

    def export(self):
        status = self.status()
        log("final", nodes=status["nodes"], peak_us=status["peak_us"], edit_us=self.max_edit,
            confirmed=status["confirmed"], ticks=status["ticks"], head=fingerprint(status["head"]))
        if not status["confirmed"]:
            raise RuntimeError("unconfirmed changes")
        current = self.base / "current.jsonl"
        count = self.send("dump", file=str(current))
        raw_size = current.stat().st_size
        versions = {"now":manifest(current)}
        if self.a.mib:
            current.unlink()
        # Do not let three older exports consume the disk safety margin.
        if self.a.mib and shutil.disk_usage(self.base).free < (9 * 1024**3 + 4 * raw_size):
            raise RuntimeError("history disk budget")
        past = self.send("history", file=str(self.base / "old"))
        for i,(name,_) in enumerate(past):
            file = self.base / ("old-%d.jsonl" % i)
            versions[name] = manifest(file)
            if self.a.mib:
                file.unlink()
        if len(versions)!=4 or count!=status["nodes"]:
            raise RuntimeError("wrong export count")
        (self.base / "items.json").write_bytes(canonical(versions))
        log("items", count=count, versions=len(versions)-1, digest=fingerprint(versions))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--compare", nargs="+", type=Path)
    parser.add_argument("--bae", type=Path)
    parser.add_argument("--server", type=Path, help="local private connection file")
    parser.add_argument("--role", choices=["milan","windows","us"])
    parser.add_argument("--mode", choices=["join","work","mini","team","trim","verify"], default="join")
    parser.add_argument("--limit", type=int, default=3_000_000, help="enforced at the forwarding host")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--count", type=int, choices=[2,3], default=2)
    parser.add_argument("--seed", type=Path)
    parser.add_argument("--meta", type=Path)
    parser.add_argument("--room")
    parser.add_argument("--relay-state", type=Path)
    parser.add_argument("--timeout", type=int, default=1500)
    parser.add_argument("--mib", type=int, choices=[0,335,1331], default=0)
    parser.add_argument("--hold", action="store_true")
    args = parser.parse_args()
    if args.compare:
        compare(args.compare)
        return
    if not args.role or not args.bae or not args.output or not args.meta:
        parser.error("missing role, bae, output or meta")
    if not 0 < args.limit <= 3_000_000:
        parser.error("bad rate")
    if args.mode != "verify" and (not args.server or not re.fullmatch(r"[a-z0-9-]{1,60}",args.room or "")):
        parser.error("missing server or room")
    if args.mib and (args.mode not in ("join","verify") or args.role=="us"):
        parser.error("large cases require two permitted peers")
    if args.role == "us" and (args.count !=3 or args.mode not in ("team","join","verify","trim")):
        parser.error("third peer is limited to the small test")
    if args.mode in ("work","mini") and args.role=="milan" and not args.relay_state:
        parser.error("missing publisher relay control")
    if args.role=="milan" or args.mode=="verify":
        if not args.seed:
            parser.error("missing publisher seed")
    if os.name == "nt" or args.role == "us":
        root = (windows_home() if os.name=="nt"
                else Path.home()/".local/share/bae-remote-0101").resolve()
        for path in (args.output, args.seed, args.meta, args.bae, args.server):
            if path and not path.resolve().is_relative_to(root):
                parser.error("path outside test root")
    if not args.output.parent.exists():
        parser.error("create the parent directory first")
    preflight(args.role,args.output.parent)
    client = Client(args)
    try:
        client.start()
    finally:
        client.close()


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        log("failure", kind=type(e).__name__, phase=str(e) if type(e) is RuntimeError else "input or runtime")
        sys.exit(1)
