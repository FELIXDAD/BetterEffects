"""Mac half of the two-process check. Only used on disposable Actions machines."""
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import time
import share_guest as g

g.need(sys.platform == "darwin" and os.getenv("GITHUB_ACTIONS") == "true" and
       os.getenv("RUNNER_ENVIRONMENT") == "github-hosted", "hosted-mac-only")
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "mac"))
import docked_panel as apple


class Mac(g.App):
    def check(self):
        self.guard.check()
        g.need(self.p.poll() is None, "mac-process-exited")

    def front(self):
        self.check()
        apple.ours.pid = self.p.pid
        # Do not dismiss an OS prompt or grant any new permissions.
        bad = apple.osa('ObjC.import("AppKit"); $.NSWorkspace.sharedWorkspace.frontmostApplication.bundleIdentifier.js')
        g.need(bad not in {"com.apple.SecurityAgent", "com.apple.CoreServicesUIAgent",
                           "com.apple.UserNotificationCenter"}, "unexpected-system-dialog")
        apple.osa(f'ObjC.import("AppKit"); $.NSRunningApplication.runningApplicationWithProcessIdentifier({self.p.pid}).activateWithOptions(2)')
        time.sleep(.42)
        apple.ours()

    def read(self):
        self.check()
        data = sp.check_output([os.environ["SEAL_AX"], "rows", str(self.p.pid)],
                               timeout=15, stderr=sp.DEVNULL)
        return [g.Control(label.strip(), tuple(rect), True, 0, False)
                for label, *rect in json.loads(data) if label.strip()]

    def click(self, row):
        self.front()
        g.need(row in self.read(), "mac-target-changed")
        apple.click(*row.center())
        time.sleep(.4)

    def menu(self, *trail):
        self.front()
        if trail == ("Composition", "New Composition"):
            apple.key("n", command=True)
        else:
            g.need(trail == ("File", "Collaborate", "Teams"), "unexpected-menu")
            # Match both the ASCII and localized macOS ellipsis in the menu title.
            apple.osa(f'''tell application "System Events" to tell (first process whose unix id is {self.p.pid})
                set choices to every menu item of menu 1 of menu item "Collaborate" of menu 1 of menu bar item "File" of menu bar 1 whose name starts with "Teams"
                if (count of choices) is not 1 then error "Teams menu"
                click item 1 of choices
            end tell''', "AppleScript")
        time.sleep(.8)

    def enter(self):
        self.front()
        apple.osa(apple.EVENTS + "key(36, 0);")
        time.sleep(.7)

    def add(self, name):
        self.front()
        g.need(name in ("M-A", "W-B", "M-B", "W-C", "M-D") and
               not g.visible(self.read(), name), "unexpected-composition")
        self.menu("Composition", "New Composition")
        self.wait("composition-name", lambda rows: g.single(rows, "OK")
                  if g.matches(rows, "Composition Name:") or
                  g.matches(rows, "Composition Name") else None)
        apple.ours()
        apple.key("a", command=True)
        apple.ours()
        sp.run(["osascript", "-e", f'''tell application "System Events"
            if unix id of (first process whose frontmost is true) is not {self.p.pid} then error "focus lost"
            keystroke "{name}"
        end tell'''], check=True, timeout=8, capture_output=True)
        time.sleep(.4)
        self.button("OK", "accept-composition")
        self.wait("created-" + name, lambda rows: g.visible(rows, name))
        g.emit("PASS created-" + name)

    def quit(self):
        self.front()
        apple.leave()
