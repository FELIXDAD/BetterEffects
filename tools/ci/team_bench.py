"""Time one full first sync per host. Report service CPU apart from client CPU."""
import json
import os
from pathlib import Path
import secrets
import signal
import shutil
import re
import socket
import subprocess as sp
import sys
import tempfile
import time

root = Path.cwd()
seed = Path(os.environ["SEED"]).resolve()
dest = Path(sys.argv[1]).resolve()
binaries = Path(os.environ["TEAM_BINS"])
ticks = os.sysconf("SC_CLK_TCK")


def cpu(proc):
    stat = Path("/proc", str(proc.pid), "stat").read_text().rsplit(")", 1)[-1].split()
    return (int(stat[11]) + int(stat[12])) / ticks


def child(name, env, work, pipe=False):
    return sp.Popen([str(binaries / name)], env=env, cwd=work, text=True, stdin=sp.PIPE,
                    stdout=sp.PIPE if pipe else sp.DEVNULL, stderr=sp.DEVNULL)


def signal_child(p):
    p.stdin.write("\n")
    p.stdin.flush()


def sample(process, work):
    # Sampling is optional on runners that do not grant perf events.
    if not shutil.which("perf"):
        return None
    return sp.Popen(["perf","record","-q","-F","49","-e","cpu-clock:u",
                     "-p",str(process.pid),"-o",str(Path(work)/"profile")],
                    stdout=sp.DEVNULL,stderr=sp.DEVNULL)


def hotspots(sample_process, work):
    if not sample_process:
        return []
    if sample_process.poll() is None:
        sample_process.send_signal(signal.SIGINT)
    sample_process.wait(timeout=20)
    if sample_process.returncode not in (0,-signal.SIGINT):
        return []
    data=sp.run(["perf","report","--stdio","--no-children","-F","overhead,symbol",
                 "--percent-limit","0.1","-i",str(Path(work)/"profile")],
                capture_output=True,text=True,errors="replace",timeout=60)
    result=[]
    for line in data.stdout.splitlines():
        # Never publish addresses, sample data or runner paths.
        match=re.match(r"^\s*([0-9.]+)%\s+\[.\]\s+([A-Za-z0-9_:<>$., &{}\-]+)$",line)
        if match and "bae_" in match[2]:
            result.append({"pct":float(match[1]),"symbol":match[2].strip()[:300]})
    return result[:20]


def trial(name):
    with tempfile.TemporaryDirectory(dir=os.environ["RUNNER_TEMP"]) as d:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            addr = sock.getsockname()
        env = dict(os.environ, HOME=d, BAE_HUB_TOKEN=secrets.token_hex(32),
                   BAE_HUB_LISTEN="%s:%d" % addr, BAE_HUB_LOG="off")
        server = child(name, env, d)
        client = probe = None
        try:
            for _ in range(120):
                assert server.poll() is None, "host startup failed"
                try:
                    with socket.create_connection(addr, timeout=1):
                        break
                except OSError:
                    time.sleep(.1)
            else:
                raise RuntimeError("no loopback host")
            client = child("first_sync", env, d, True)
            assert client.stdout.readline().strip() == "READY", "could not load fixture"
            probe = sample(server,d)
            time.sleep(.25)
            before = cpu(server)
            client_before = cpu(client)
            signal_child(client)
            event = client.stdout.readline().strip().split()
            assert len(event) == 5 and event[0] == "DONE", "sync did not converge"
            seconds = cpu(server) - before
            client_seconds = cpu(client) - client_before
            usec, tx, rx, docs = map(int, event[1:])
            assert seconds > 0 and docs > 0
            stats = dict(elapsed_us=usec, host_cpu_s=round(seconds,3),
                         host_cpu_one_core_pct=round(100_000_000*seconds/usec,2),
                         clients_cpu_s=round(client_seconds,3),sent_bytes=tx,
                         received_bytes=rx,matched_docs=docs)
            stats["hotspots"]=hotspots(probe,d)
            print("SYNC_RESULT",name,json.dumps({k:v for k,v in stats.items() if k != "hotspots"}),flush=True)
            signal_child(client)
            assert client.wait(timeout=120) == 0
            if name == "standalone":
                server.send_signal(signal.SIGTERM)
            else:
                signal_child(server)
            assert server.wait(timeout=170) == 0, "could not stop cleanly"
            return stats
        finally:
            for p in (probe,server,client):
                if p and p.poll() is None:
                    p.kill()
                    p.wait()


results = {"seed_bytes":seed.stat().st_size,
           "candidate":"9ee8b4c2556482eaaa2086cda97241088401c475"}
for mode in ("standalone","slim"):
    results[mode] = trial(mode)
    dest.write_text(json.dumps(results,indent=2))
for metric in ("elapsed_us","host_cpu_s"):
    change = results["slim"][metric]/results["standalone"][metric]-1
    results[metric+"_change_pct"] = round(change*100,3)
    print("DELTA",metric,results[metric+"_change_pct"])
results["over_5pct"] = results["slim"]["elapsed_us"] * 100 > results["standalone"]["elapsed_us"] * 105
dest.write_text(json.dumps(results,indent=2))
