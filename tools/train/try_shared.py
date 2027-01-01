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
folder = Path(os.environ["RUNNER_TEMP"]) / "package-test"
proof = ROOT / "proof"
shared = folder / "Shared"
project = shared / "Studio.bae"
branch = "BAE 0.2.17 -"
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
    wait(lambda: ('BAE 0.2.16 -' if client=='second' else branch) in title(w), "candidate label in the title", 25)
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
        if w.find(r"^Keep All$"):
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
    assert before.version == "0.2.16", before.version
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
    good("created-in-0.2.16", project.stat().st_size)
    return before


def read_old(before):
    copy = folder / "FromCandidate.bae"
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
        good("candidate-opened-by-0.2.16", sorted(read), mark)
    finally:
        assert s.end() == 0


def pair(new, old):
    before = seed(old)
    a = launch("first", new)
    assert "Original" in names(a) and current_project(a) == project.name
    evidence(a, "old-opened")
    good("old-opened-by-candidate", title(a))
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
    if os.environ["PICK"] == "disconnect":
        disconnect(a, b)
        save(b)
        save(a)
        close(b)
        close(a)
        time.sleep(4)
        fresh = launch("reopened", new)
        assert set(names(fresh)) == {"Original", peer, "OfflineA", "OfflineB"}
        good("reopened-after-reconnect", names(fresh))
        close(fresh)
        return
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
    if MAC:
        assert any(row[0] == "1 Hour" for row in json.loads((c.out / "persisted.json").read_bytes()))
    read_old(before)
    history(c)
    restore(c)
    close(c)
    good("closed-after-history")


def windows_mount():
    # Keep handles to the physical project open while taking its only visible path offline.
    assert not MAC and shared == Path(os.environ["RUNNER_TEMP"]) / "package-test/Shared"
    store = folder / "Backing"
    store.mkdir()
    sp.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(shared), str(store)], check=True)
    assert shared.is_junction() and shared.samefile(store)


def disconnect(a, b):
    away = folder / "Offline"
    assert project.exists() and not away.exists()
    if MAC:
        shared.rename(away)
    else:
        store = folder / "Backing"
        assert shared.is_junction() and shared.samefile(store)
        os.rmdir(shared)  # Only the test junction; never the backing directory.
        assert (store / project.name).is_file()
        shared.touch(exist_ok=False)
    try:
        time.sleep(5)
        for w, item in [(a, "OfflineA"), (b, "OfflineB")]:
            assert w.js(f'app.project.items.addComp("{item}",320,180,1,1,25);"ok";') == "ok"
        time.sleep(5)
        assert not project.exists()
        assert "OfflineA" in names(a) and "OfflineB" not in names(a)
        assert "OfflineB" in names(b) and "OfflineA" not in names(b)
        for w in [a, b]:
            focus(w)
            evidence(w, "offline")
        good("separated", names(a), names(b))
    finally:
        start = time.monotonic()
        if MAC:
            if shared.exists():
                shared.rename(folder / "WhileOffline")
            away.rename(shared)
        else:
            assert shared.is_file() and shared.stat().st_size == 0
            shared.rename(away)
            sp.run(["cmd.exe", "/d", "/c", "mklink", "/J", str(shared), str(store)], check=True)
            assert shared.is_junction() and shared.samefile(store) and project.is_file()
    expected = {"OfflineA", "OfflineB", "Original", peer}
    wait(lambda: expected == set(names(a)) == set(names(b)), "bidirectional catch-up without a reopen", 120)
    good("reconnected", round(time.monotonic() - start, 3), names(a), names(b))
    for w in (b, a):
        focus(w)
        evidence(w, "reconnected")


def restore(w):
    w.tap(mark)
    w.tap(r"^Restore(?:[.]{3}|…)$")
    wait(lambda: w.find("Restore the project|^Restore$") and any(box[1] > 45 for box in w.find("^Restore$")), "restore confirmation")
    evidence(w, "confirm-restore")
    rect, = [box for box in w.find("^Restore$") if box[1] > 45]
    w.click(mid(rect))
    wait(lambda: names(w) == ["Original"], "restore original version", 35)
    evidence(w, "restored")
    good("restored", names(w))
    w.key("Ctrl+Z")
    wait(lambda: peer in names(w), "undo the restore", 30)
    good("undo-restore", names(w))
    evidence(w, "undone")
    save(w)


def thin(exe):
    global shared, project
    source, = (ROOT / "fixture").rglob("History.bae")
    shared = folder / "HistoryCheck"
    shared.mkdir()
    project = shared / "Studio.bae"
    shutil.copyfile(source, project)
    assert hashlib.sha256(source.read_bytes()).hexdigest() == os.environ["HISTORY_DIGEST"]
    os.environ["BAE_HOME"] = str(folder / "inspect")
    def inspect(name):
        data = json.loads(sp.check_output([exe, "size", project], timeout=60))
        assert data["file_bytes"] == project.stat().st_size
        (proof / (name + ".json")).write_text(json.dumps(data, indent=2))
        return data["file_bytes"], data["payload_bytes"]["effect_state"]
    before, initial = inspect("original")
    assert initial["history_bytes"] > 0
    original = json.loads(sp.check_output([exe, "export-json", project], timeout=60))
    w = launch("history", exe)
    evidence(w, "before-close")
    w.menu("File", "Close Project")
    wait(lambda: "Studio" not in title(w), "close the file to compact history", 40)
    wait(lambda: project.exists() and project.stat().st_size < before // 2, "obsolete history removed", 55)
    w.stop(graceful=True)
    time.sleep(2)
    after, current = inspect("compacted")
    assert current["history_bytes"] < initial["history_bytes"]
    assert current["current_bytes"] == initial["current_bytes"] > 0
    assert json.loads(sp.check_output([exe, "export-json", project], timeout=60)) == original
    s = Session(Program(str(exe), folder), str(project))
    try:
        assert s.open and "KeepMe" in json.dumps(s.call("history_list"))
    finally:
        assert s.end() == 0
    good("compacted", before, after, initial, current, "KeepMe", "unchanged project")


def mixed(new, old):
    before = seed(old)
    a = launch("first", new)
    b = launch("second", old)
    assert a.app.process.pid != b.app.process.pid
    wait(lambda: a.find("^Keep All$") or (list(a.home.rglob("collab-client-id")) and list(b.home.rglob("collab-client-id"))), "two active clients", 60)
    time.sleep(3)
    keep_all(a)
    stale_invitation(a)
    assert current_project(a) == current_project(b) == project.name
    assert names(a) == names(b) == ["Original"]
    ids = [next(w.home.rglob("collab-client-id")).read_text().strip() for w in (a, b)]
    assert ids[0] and ids[1] and ids[0] != ids[1]
    good("two-real-versions", title(a), title(b), "independent identities")
    for w, other, label in ((b, a, peer), (a, b, "NewBird")):
        focus(w)
        t = time.monotonic()
        assert w.js(f'app.project.items.addComp("{label}",320,180,1,1,25);"ok";') == "ok"
        wait(lambda: label in names(other), "peer edit without reopening or saving", 100)
        good("peer-edit", label, round(time.monotonic() - t, 3), names(other))
        focus(other)
        evidence(other, "peer-edit")
    target = {"Original", peer, "NewBird"}
    assert set(names(a)) == set(names(b)) == target
    save(b)
    save(a)
    close(b)
    close(a)
    time.sleep(4)
    read_old(before)
    again = launch("reopened", new)
    assert set(names(again)) == target
    good("reopened-after-mixed-edits", names(again))
    close(again)


def fonts(new, old):
    missing = "BAE-Acceptance-Absent-Font"
    s = Session(Program(str(old), folder), "--create", str(project))
    try:
        assert s.open
        result = s.script('var c=app.project.items.addComp("Subtitle",320,180,1,1,25), l=c.layers.addText("Missing"), t=l.property("ADBE Text Properties").property("ADBE Text Document"), d=t.value; d.font="BAE-Acceptance-Absent-Font"; t.setValue(d); t.value.font;')
        assert result == missing, result
    finally:
        assert s.end() == 0
    w = launch("first", new)
    wait(lambda: w.find(missing), "absent font in alert", 90)
    evidence(w, "missing")
    def preferences():
        if MAC:
            apple.ours()
            apple.osa(apple.EVENTS + "key(40,1048576);")
        else:
            w.key("Ctrl+K")
        time.sleep(1)
    preferences()
    alerts = evidence(w, "modal")
    assert w.find(missing) and not w.find("^Cancel$")
    w.key("Enter")
    wait(lambda: not w.find(missing), "alert dismissed")
    if not w.find("^Cancel$"):
        preferences()
    wait(lambda: w.find("^Cancel$"), "preferences available")
    evidence(w, "preferences")
    assert not w.find(missing)
    w.key("Esc")
    wait(lambda: not w.find("^Cancel$"), "preferences closed")
    good("missing-font-alert", missing, "modal, dismissed, preferences usable")
    close(w)

if __name__ == "__main__":
    proof.mkdir(exist_ok=True)
    if not MAC and os.environ["PICK"] == "disconnect":
        folder.mkdir(parents=True)
        windows_mount()
    else:
        shared.mkdir(parents=True)
    (folder / "user/Documents").mkdir(parents=True)
    os.environ.update(HOME=str(folder / "user"), BAE_HOME=str(folder / "base"), BAE_LANG="en")
    kit = ROOT / "package"
    assert (kit / "commit.txt").read_text().strip() == os.environ["BAE_BUILD_SHA"]
    archive, = kit.rglob("BAE-0.2.17-" + OLD[0])
    sha = hashlib.sha256(archive.read_bytes()).hexdigest()
    assert sha == (kit / "candidate.sha256").read_text().split()[0]
    good("archive", sha)
    new = unpack(archive, folder / "new")
    old = earlier(folder) if os.environ["PICK"] != "thin" else None
    (folder / "paths.json").write_text(json.dumps([str(new), str(old)]))
    clients = []
    try:
        if os.environ["PICK"] == "thin":
            thin(new)
        else:
            {"mixed":mixed,"fonts":fonts}[os.environ["PICK"]](new, old)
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
