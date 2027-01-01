"""Two installed desktop clients and a previous release. Run only on a disposable desktop."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import time
import traceback
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tools" / name) for name in ("windows", "versions")]
from seal_package import earlier, unpack, OLD, MAC
from seal_ui import Desktop, mid, wait
from versions import Program, Session
if MAC:
    from seal_ui import apple
else:
    from seal_ui import U

assert os.environ.get("GITHUB_ACTIONS") == "true" and sys.platform in ("win32", "darwin")
folder = Path(os.environ["RUNNER_TEMP"]) / "beta-test"
proof = ROOT / "proof"
shared = folder / "Shared"
project = shared / "Studio.bae"
branch = "0.2.17-beta.2"
mark = "BeforePeer"
peer = "PeerBird"
get_names = ('var n=[];for(var i=1;i<=app.project.numItems;i++)n.push(app.project.item(i).name);'
             'n.join(",");')


def log(*args):
    print(time.strftime("%H:%M:%S"), *args, flush=True)


def good(name, *facts):
    log("PASS", name, *facts)
    with (proof / "results.txt").open("a", encoding="utf-8") as f:
        print(name, *facts, file=f)


def title(w):
    if MAC:
        pid = w.app.process.pid
        return apple.osa(f'tell application "System Events" to tell (first process whose unix id is {pid}) to get name of window 1', "AppleScript")
    line = ctypes.create_unicode_buffer(2048)
    U.GetWindowTextW(w.app.window, line, len(line))
    return line.value


def focus(w):
    pid = w.app.process.pid
    assert w.app.process.poll() is None
    if MAC:
        apple.ours.pid = pid
        apple.osa(f'tell application "System Events" to set frontmost of (first process whose unix id is {pid}) to true', "AppleScript")
        time.sleep(1.0)
        apple.ours()
    else:
        w.app.front()
        assert U.GetForegroundWindow() == w.app.window
    log("Front", pid, title(w))


def rows(w, name):
    lines = w.rows()
    (w.out / (name + ".json")).write_text(json.dumps(lines, ensure_ascii=False), encoding="utf-8")
    return lines


def evidence(w, name):
    time.sleep(.8)
    w.shot(name)
    return rows(w, name)


def names(w):
    return w.js(get_names).split(",")


def current_project(w):
    return w.js('app.project.file ? String(app.project.file.name) : "";')


def launch(client, exe):
    w = Desktop(exe, proof / client)
    clients.append(w)
    direct = MAC and client != "first"
    if direct:
        # Address this exact desktop by PID. Finder may complete the shared file
        # as its live, hidden folder when another editor is present.
        import seal_ui
        class SharedMac(seal_ui.Mac):
            def __init__(self, exe, out, home):
                self.home = home
                self.log = (out / "bae.txt").open("ab")
                self.session, self.n = None, 0
                self.process = sp.Popen([exe, "--log", "info", str(project)], stdout=self.log,
                                        stderr=self.log, env={**os.environ, "BAE_HOME": str(home)})
                apple.ours.pid = self.process.pid
        seal_ui.Mac = SharedMac
    w.open()
    focus(w)
    wait(lambda: branch in title(w), "trial label in the title", 25)
    log("Opening shared project", client)
    if not direct:
        w.key("Ctrl+O")
        w.choose(project)
    wait(lambda: "Studio" in title(w), "shared Studio", 45)
    return w


def keep_all(w):
    if w.find(r"^Keep All$"):
        focus(w)
        evidence(w, "welcome")
        w.tap(r"^Keep All$")
        wait(lambda: not w.find(r"^Keep All$"), "accepted first invitation")
        time.sleep(.8)


def stale_invitation(w):
    # The first client may be confirming a choice which the second already saved.
    stale = r"^The project or its history settings changed[.] Open the settings again[.]$"
    if w.find(stale):
        focus(w)
        evidence(w, "concurrent-settings")
        w.tap("^OK$")
        wait(lambda: not w.find(stale), "stale history settings warning dismissed")
        good("stale-choice-rejected")


def period(w, name):
    w.menu("File", "Collaborate", "Keep Edit History..." if MAC else "Keep Edit History")
    wait(lambda: w.find(r"^Keep Edit History$|^1 Hour$|^1 Day$"), "history picker")
    controls = evidence(w, name)
    candidates = []
    for label, x, y, r, b in controls:
        if label in ("Keep Edit History", "1 Hour", "All", "1 Day", "7 Days") and 125 <= r-x <= 188 and 14 <= b-y <= 34:
            candidates.append((label, x, y, r, b))
    log("Picker", candidates)
    assert candidates, [c for c in controls if re.search("History|Hour|Day|All", c[0])]
    return mid(min(candidates, key=lambda a: abs(a[3]-a[1]-144))[1:])


def select_hour(w):
    w.click(period(w, "before-hour"))
    wait(lambda: w.find(r"^1 Hour$"), "one hour choice")
    choices = evidence(w, "choices")
    assert all(any(e[0] == val for e in choices) for val in ("7 Days", "1 Day", "1 Hour"))
    w.tap("^1 Hour$")
    wait(lambda: not w.find("^7 Days$"), "dropdown closed")
    evidence(w, "one-hour")
    w.tap("^OK$")
    wait(lambda: not w.find("^OK$"), "settings applied")
    good("one-hour-selected")


def save(w):
    focus(w)
    tick = project.stat().st_mtime_ns
    w.key("Ctrl+S")
    time.sleep(3)
    log("Save", tick, project.stat().st_mtime_ns, project.stat().st_size, title(w))
    assert "Studio" in title(w) and current_project(w) == project.name


def close(w):
    focus(w)
    w.menu("File", "Close Project")
    wait(lambda: "Studio" not in title(w), "project closed", 40)
    assert not current_project(w)
    log("Closed", w.app.process.pid)
    w.stop(graceful=True)
    time.sleep(1)


def history(w):
    w.menu("Window", "Version History")
    time.sleep(2)
    evidence(w, "versions")
    w.tap(mark)
    w.tap("^View Version$")
    wait(lambda: mark in title(w) and "Read Only" in title(w), "read-only version shown", 35)
    evidence(w, "past")
    good("past-read-only", title(w))
    w.tap("^Return$" if w.find("^Return$") else "^Return to Current Version$")
    wait(lambda: mark not in title(w) and "Read Only" not in title(w), "return to current", 30)
    assert peer in names(w)
    evidence(w, "current")
    good("history-return", title(w), names(w))


def seed(old):
    before = Program(str(old), folder)
    assert before.version == "0.2.15", before.version
    s = Session(before, "--create", str(project))
    try:
        assert s.open
        assert s.script('app.project.items.addComp("Original",320,180,1,1,25);"ok";') == "ok"
    finally:
        assert s.end() == 0
    s = Session(before, str(project))
    try:
        assert s.open
        resp = s.ask("tools/call", {"name": "history_checkpoint", "arguments": {"name": mark}})
        assert not resp.get("isError"), resp
        reply = json.loads(resp["content"][0]["text"])
        assert mark in json.dumps(reply), reply
        log("Named version", reply.get("output", reply).get("saved"))
    finally:
        assert s.end() == 0
    good("created-in-0.2.15", project.stat().st_size)
    return before


def read_old(before):
    copy = folder / "FromTrial.bae"
    shutil.copyfile(project, copy)
    assert zipfile.is_zipfile(copy)
    with zipfile.ZipFile(copy) as z:
        assert not z.testzip()
    s = Session(before, str(copy))
    try:
        assert s.open
        read = s.script(get_names).split(",")
        assert "Original" in read and peer in read, read
        assert mark in json.dumps(s.call("history_list"))
        good("trial-opened-by-0.2.15", sorted(read), mark)
    finally:
        assert s.end() == 0


def pair(new, old):
    before = seed(old)
    a = launch("first", new)
    assert "Original" in names(a) and current_project(a) == project.name
    evidence(a, "old-opened")
    good("old-opened-by-trial", title(a))
    b = launch("second", new)
    assert a.app.process.pid != b.app.process.pid
    wait(lambda: a.find("^Keep All$") or b.find("^Keep All$"), "shared project invitation", 70)
    for w in (b, a):
        keep_all(w)
    for w in (a, b):
        stale_invitation(w)
    assert current_project(b) == project.name and "Original" in names(b)
    assert peer not in names(a)
    ids = [next(w.home.rglob("collab-client-id")).read_text().strip() for w in (a, b)]
    assert ids[0] and ids[1] and ids[0] != ids[1]
    good("two-clients", a.app.process.pid, b.app.process.pid, "independent identities")
    focus(b)
    t = time.monotonic()
    assert b.js(f'app.project.items.addComp("{peer}",320,180,1,1,25);"ok";') == "ok"
    wait(lambda: peer in names(a), "peer edit on the first client without reopening or saving", 100)
    good("peer-edit", round(time.monotonic() - t, 3), names(a))
    evidence(b, "peer-edit")
    focus(a)
    evidence(a, "received")
    stale_invitation(a)
    select_hour(a)
    time.sleep(4)
    save(b)
    save(a)
    close(b)
    close(a)
    time.sleep(5)
    c = launch("reopened", new)
    assert "Original" in names(c) and peer in names(c)
    good("reopened", names(c))
    period(c, "persisted")
    c.tap("^Cancel$")
    wait(lambda: not c.find("^Cancel$"), "back to project")
    history(c)
    close(c)
    read_old(before)
    good("closed-after-history")


if __name__ == "__main__":
    proof.mkdir(exist_ok=True)
    shared.mkdir(parents=True)
    (folder / "user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(folder / "user"), BAE_HOME=str(folder / "base"), BAE_LANG="en")
    kit = ROOT / "product"
    assert (kit / "commit.txt").read_text().strip() == os.environ["TRIAL_SHA"]
    archive = kit / ("BAE-0.2.17-beta.2-" + OLD[0])
    sha = hashlib.sha256(archive.read_bytes()).hexdigest()
    assert (sha, archive.name) in [(h, n.lstrip("*")) for h, n in (row.split() for row in (kit / "SHA256SUMS.txt").read_text().splitlines())]
    good("archive", sha)
    new = unpack(archive, folder / "new")
    old = earlier(folder)
    (folder / "paths.json").write_text(json.dumps([str(new), str(old)]))
    clients = []
    try:
        pair(new, old)
    except Exception:
        traceback.print_exc()
        for w in clients:
            if w.app and w.app.process.poll() is None:
                try:
                    log("Last state", title(w))
                    rows(w, "failure")
                    w.shot("failure")
                except Exception:
                    traceback.print_exc()
        raise
    finally:
        for w in reversed(clients):
            if w.app and w.app.process.poll() is None:
                w.stop()
