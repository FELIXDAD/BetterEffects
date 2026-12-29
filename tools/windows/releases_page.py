"""GitHub's releases page as the RELEASED BAE sees it: it asks https://github.com through a proxy that is this program, whose
certificate only the BAE that is walked is told of. Same names as tools/windows/releases_page.py, for update_itself.py here and there.
On Windows curl looks at the machine's certificates: only for a machine that is thrown away (the workflow puts ours there)."""
import glob, os, re, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import github as G
CERT = os.environ.get("UPDATE_CERT") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "cert")
PORT = 8129


class Page:
    latest, packages, asked = "0.0.1", {}, []


def downloaded():
    names = [path.rsplit("/", 1)[-1] for path, _ in Page.asked]
    return [name for name in names if name in Page.packages and not name.endswith(".sig")]


def publish(package):
    version = re.search(r"-(\d+\.\d+\.\d+)-", os.path.basename(package))[1]
    small = glob.glob(os.path.join(os.path.dirname(package), f"BAE-{version}-from-*.zip"))
    kind = os.path.basename(package).split(version)[1].rsplit(".", 1)[0]
    for file in (package, *(s for s in small if kind in s)):
        for one in (file, file + ".sig"):
            Page.packages[os.path.basename(one)] = one
    Page.latest = version
    return version


def env():
    return G.env(CERT, PORT)


def serve():
    G.serve(CERT, Page, PORT)
    os.environ.update(env())


# REAL: nobody stands in for GitHub; what was downloaded is in BAE's own log.
if os.environ.get("REAL"):
    def serve(): pass
    def env(): return {"NO_PROXY": "127.0.0.1"}
    def downloaded():
        found = []
        for log in sorted(glob.glob(os.path.join(os.environ["REAL"], "**", "logs", "bae-*.log"), recursive=True), key=os.path.getmtime):
            found += re.findall(r"updater: (BAE-[\w.-]+): (\d+) bytes in (\S+) from (\S+)", re.sub(r"\x1b\[[0-9;]*m", "", open(log, encoding="utf-8", errors="replace").read()))
        print("BAE's log:", found, flush=True)
        return [name for name, *_ in found]
