"""One private two-process smoke check on the publisher machine."""
import argparse
from pathlib import Path
import subprocess
import sys
import time
from guard import log, only_ours, preflight
from remote import compare


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--hub", type=Path, required=True)
    parser.add_argument("--bae", type=Path, required=True)
    parser.add_argument("--seed", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    a = parser.parse_args()
    base = a.output.resolve()
    preflight("milan", base.parent)
    base.mkdir(mode=0o700)
    relay = base/"relay"
    tools = Path(__file__).parent.resolve()
    processes = []
    def launch(name, tool, flags):
        with (base/(name+".log")).open("xb") as out:
            p = subprocess.Popen([sys.executable, "-B", str(tools/(tool+".py")), *map(str,flags)],
                                 stdin=subprocess.DEVNULL, stdout=out, stderr=out)
        processes.append(p)
        log("owned", name=name, pid=p.pid)
        return p
    try:
        hub = launch("host","relay",["--state",relay,"--hub",a.hub,"--lifetime",270])
        link = relay/"link.json"
        start = time.monotonic()
        while not link.exists():
            if hub.poll() is not None or time.monotonic()-start > 25:
                raise RuntimeError("no Hub")
            time.sleep(.15)
        common = ["--bae",a.bae,"--mode","mini","--server",link,"--room","pair",
                  "--meta",str(a.seed)+".json","--relay-state",relay,"--timeout",90]
        pub = launch("publisher","remote",common+["--role","milan","--output",base/"one","--seed",a.seed])
        while '"event":"content"' not in (base/"publisher.log").read_text():
            if pub.poll() is not None or time.monotonic()-start>60:
                raise RuntimeError("publisher did not start")
            time.sleep(.3)
        sub = launch("peer","remote",common+["--role","windows","--output",base/"two"])
        while pub.poll() is None or sub.poll() is None:
            if any(p.poll() not in (0,None) for p in (sub,pub)) or time.monotonic()-start>235:
                raise RuntimeError("pair did not finish")
            time.sleep(.4)
        if pub.returncode or sub.returncode:
            raise RuntimeError("invalid result")
        compare([base/"one/items.json",base/"two/items.json"])
        (relay/"STOP").touch()
        if hub.wait(10):
            raise RuntimeError("Hub stopped with error")
        trace = (base/"host.log").read_text()
        if '"event":"cut"' not in trace or '"event":"restored"' not in trace:
            raise RuntimeError("missing disconnect")
    finally:
        for p in reversed(processes):
            only_ours(p)


if __name__ == "__main__":
    main()
