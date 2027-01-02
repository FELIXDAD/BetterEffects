"""Disposable owner fixture for one isolated GitHub Windows runner only."""
import os
import re
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

import share_guest as g


def report(app):
    if not app:
        return
    print("last stage", app.step, "exit", app.p.poll())
    try:
        rows = app.read()
        print("UI elements", len(rows), "focus", [r.kind for r in rows if r.focus])
        known = g.SAFE | {g.BLANK, g.NOTICE, "24 hours", "1 hour", "Once", "Share This Project",
                          "Server key mismatch. Connection stopped.", "This Computer",
                          "Copy Link", "Skip and Open", "Invite", "Close Window",
                          "Composition Name", "Composition Settings", "Teams",
                          "Invitation link or six-digit code", "No invited members yet.",
                          "Join Project", "Invite a Colleague", "Getting Ready", "Connecting…",
                          "Keep Edit History", "1 Day", "Editing Together", "Keep All", "Syncing…", "Shared", "The hub is not responding", "View Only"}
        print("known controls", [(r.text, r.kind, r.enabled, r.focus) for r in rows
                                  if r.text in known][:50])
    except Exception as e:
        print("diagnostics", type(e).__name__)


def launch_owner(exe, root, guard, reopen):
    a = g.App(guard, exe, root / "host", root / ("resumed" if reopen else "first"),
              guest=False, reuse=reopen)
    a.wait("owner-drawn", lambda rows: len(rows) > 24, 50)
    time.sleep(1.8)
    return a


def create(a, root):
    a.add("M-A")
    a.menu("File", "Collaborate", "Teams")
    a.button("Share This Project", "start-host")
    a.button("24 hours", "open-expiration")
    a.button("1 hour", "select-one-hour")
    a.wait("single-use", lambda rows: g.visible(rows, "1 hour") and g.visible(rows, "Once"))
    a.button("Create Invitation", "create")
    a.button("Copy Link", "copy-on-throwaway-runner")
    cmd = ["pbpaste"] if sys.platform == "darwin" else [
        "powershell.exe", "-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"]
    inv = g.invite(subprocess.check_output(cmd, stderr=subprocess.DEVNULL, timeout=12).decode("ascii"))
    team, = a.entries()
    peer = team["place"]["Secure"]
    g.need(team["project"] == inv.project and peer["fingerprint"] == inv.pin
           and set(inv.addresses) <= set(peer["addresses"]), "owner-invite-mismatch")
    a.button("Done", "return-to-owner")
    a.wait("owner-online", g.shared)
    print("PASS one-hour single-use invitation")
    return inv


def run(exe, root, guest):
    g.need(os.environ.get("GITHUB_ACTIONS") == "true" and
           os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted", "hosted-ci-only")
    if sys.platform == "win32":
        g.setup()
        g.other_processes(set())
        g.need(g.desktop_name(g.U.GetThreadDesktop(g.K.GetCurrentThreadId())).startswith("bae-check-"),
               "test-desktop")
    elif sys.platform == "darwin":
        from share_apple import Mac
        g.App = Mac
    else:
        raise g.Stop("desktop")
    g.SAFE.add("M-Y")
    guards = []
    a = b = None

    def guard():
        item = g.Guard()
        guards.append(item)
        return item

    def relay(event):
        nonlocal a
        print(event)
        if event.startswith("WAIT owner observed"):
            a.wait("owner-got-W-B", lambda rows: g.visible(rows, "W-B") and g.shared(rows)
                   and not g.matches(rows, "Keep All") and not g.matches(rows, "OK"), 30)
            a.add("M-B")
        elif event.startswith("WAIT owner quit"):
            a.quit()
            end = time.monotonic() + 19
            while a.p.poll() is None and time.monotonic() < end:
                try:
                    options = [r for r in a.read() if r.text in ("Don't Save", "Don’t Save")]
                except Exception:
                    options = []
                if len(options) == 1:
                    a.click(options[0])
                time.sleep(.25)
            g.need(a.p.poll() == 0, "owner-quit")
            a.guard.close()
            print("PASS owner quit")
        elif event.startswith("WAIT owner reopen"):
            path = root / "host/config/preferences.json"
            prefs = g.json.loads(path.read_text(encoding="utf-8"))
            prefs["data"]["startup_repair.enable_home_screen"] = True
            path.write_text(g.json.dumps(prefs),encoding="utf-8")
            a = launch_owner(exe, root, guard(), True)
            teams = a.entries()
            g.need(teams and len(teams) == 1, "saved-owner")
            a.front()
            a.button("Teams", "owner-home-teams", 25)
            a.button(teams[0]["name"], "open-original-team")
            def resumed(rows):
                if g.matches(rows, "Check Again"):
                    return g.single(rows, "Open Project")
                return g.visible(rows, "W-C") and g.shared(rows)
            current = a.wait("original-team", resumed, 44)
            if getattr(current, "text", "") == "Open Project":
                a.click(current)
            a.wait("owner-got-W-C", lambda rows: g.visible(rows, "W-C") and g.shared(rows), 55)
            a.add("M-D")
        elif event.startswith("WAIT owner revoke"):
            a.menu("File", "Collaborate", "Teams")
            a.button("Invite", "invite-menu")
            a.button("Manage Members", "members")
            a.button("Remove...", "revoke")
            a.wait("only-test-device", lambda rows: g.visible(rows, "Remove this device from the project?"))
            a.button("Remove", "confirm-removal")
            a.wait("member-removed", lambda rows: g.visible(rows, "No invited members yet."))
            a.button("Back", "back")
            a.button("Cancel", "close-invitations")
        elif event.startswith("WAIT owner create"):
            a.add("M-Y")
            a.wait("local-M-Y", lambda rows: g.visible(rows, "M-Y"))
        elif event.startswith("PASS guest local team"):
            rows = a.read()
            g.need(not g.visible(rows, "W-X") and g.visible(rows, "M-Y"), "removed-still-syncing")
            print("PASS no edits after removal")

    try:
        a = launch_owner(exe, root, guard(), False)
        inv = create(a, root)
        b = g.App(guard(), guest, root / "guest", root / "shots")
        g.walk(b, inv, relay)
        g.need(a.p.poll() is None and b.p.poll() is None, "lost-window")
        print("PASS guest complete")
    except BaseException as e:
        print("FAIL", type(e).__name__, str(e) if isinstance(e, g.Stop) else "")
        print("source lines", [(f.name, f.lineno) for f in traceback.extract_tb(e.__traceback__)[-7:]])
        report(a)
        report(b)
        return 1
    finally:
        for item in reversed(guards):
            item.close()
    return 0


if __name__ == "__main__":
    with open(sys.argv[2], "x", encoding="utf-8", buffering=1) as output:
        sys.stdout = output
        try:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as scratch:
                code = run(Path(sys.argv[1]).resolve(), Path(scratch), Path(sys.argv[3]).resolve())
        except BaseException as exc:
            print("FAIL setup", type(exc).__name__, str(exc) if isinstance(exc, g.Stop) else "")
            print("source lines", [(f.name, f.lineno) for f in traceback.extract_tb(exc.__traceback__)[-7:]])
            code = 1
        finally:
            sys.stdout = sys.__stdout__
        sys.exit(code)
