"""Nothing a test sends may reach a window of the user's (12-29: keys of tests stood in their Feishu).

`check` looks three times: who is in front (System Events), who has the keyboard (a program without a Dock icon can have it while
System Events names another: Feishu's screenshot on 12-29), and whether a window of others lies over the whole screen.

    with guard.ours(pid_of):         # hides chat and browsers, checks the pointer's lock; shows them again afterwards
        guard.check(pid, at=(x, y))  # before EVERY click: the program in front is ours, and its window is the uppermost there, or the test ends
        with guard.pressing(pid, "r", "command"):   # around EVERY key: looks before it, and again after it whether the keys are still ours
            ...                                     # (send it)
"""

import contextlib
import json
import os
import subprocess
import time

# Chat, mail and browsers, by what they are and not by what they are called.
OTHERS = ("com.electron.lark", "com.bytedance.", "com.larksuite.", "com.tencent.", "com.google.Chrome", "com.apple.Safari", "com.microsoft.edgemac",
          "org.mozilla.", "company.thebrowser.", "com.brave.", "com.apple.mail", "com.apple.MobileSMS", "com.microsoft.teams", "com.tinyspeck.", "ru.keepcoder.")


# Keys that others take wherever they are pressed (12-29: Alt+Shift+R of a test began a recording in the user's Feishu): never on this Mac.
TAKEN = {("r", frozenset({"option", "shift"})): "Feishu's recording", ("s", frozenset({"option", "shift"})): "Feishu", ("a", frozenset({"command", "shift"})): "Feishu's screenshot"}
MODIFIERS = {"alt": "option", "opt": "option", "option": "option", "o": "option", "shift": "shift", "s": "shift", "cmd": "command", "command": "command", "meta": "command", "c": "command",
             "ctrl": "control", "control": "control", "t": "control"}
CODES = {0: "a", 1: "s", 15: "r"}


class NotOurs(SystemExit):
    """Something else is in front: nothing more is sent."""


def system_events(line):
    done = subprocess.run(["osascript", "-e", f'tell application "System Events" to {line}'], capture_output=True, text=True, timeout=20)
    if done.returncode:
        raise NotOurs(f"STOPPED: System Events does not answer: {done.stderr.strip()[:200]}")
    return done.stdout.strip()


def in_front():
    """The program in front: its number and name."""
    number, _, name = system_events("tell (first process whose frontmost is true) to return (unix id as text) & \" \" & name").partition(" ")
    return int(number), name


def has_keys():
    """The program the keys go to: its number. (A small program asks: Python would become one with a Dock icon, and come to the front.)"""
    try:
        done = subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)), "keys_go_to")], capture_output=True, text=True, timeout=10)
        number = int(done.stdout)
    except (OSError, ValueError, subprocess.TimeoutExpired) as e:
        raise NotOurs(f"STOPPED: nobody can tell who has the keyboard: {e}") from e
    if not number:
        raise NotOurs("STOPPED: the system does not say who has the keyboard")
    return number


# Every window on the screen, the uppermost first. Those of the system are named by who has them, not guessed.
WINDOWS = """ObjC.import("AppKit"); ObjC.import("CoreGraphics");
const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1, 0))), of = {};
const id = pid => of[pid] ??= ObjC.unwrap($.NSRunningApplication.runningApplicationWithProcessIdentifier(pid).bundleIdentifier) || "";
const s = $.NSScreen.screens, screens = []; for (let i = 0; i < s.count; i++) screens.push(s.objectAtIndex(i).frame.size);
JSON.stringify({screens: screens.map(z => [z.width, z.height]), windows: all.map(w => ({pid: w.kCGWindowOwnerPID, owner: w.kCGWindowOwnerName || "", id: id(w.kCGWindowOwnerPID),
    layer: w.kCGWindowLayer, alpha: w.kCGWindowAlpha, left: w.kCGWindowBounds.X, top: w.kCGWindowBounds.Y, width: w.kCGWindowBounds.Width, height: w.kCGWindowBounds.Height}))});"""


def on_screen():
    done = subprocess.run(["osascript", "-l", "JavaScript", "-e", WINDOWS], capture_output=True, text=True, timeout=20)
    try:
        return json.loads(done.stdout)
    except ValueError:
        raise NotOurs(f"STOPPED: the windows on the screen are not to be had: {done.stderr.strip()[:200]}") from None


def lets_through(w, screens):
    """The system's own over the whole screen, which are always there and let every click through. (Not on other layers: the Dock takes the
    clicks in Launchpad and Mission Control.)"""
    if w["alpha"] < 0.01 or w["owner"] == "Window Server":
        return True
    return w["layer"] in (20, 21) and w["id"] in ("com.apple.dock", "com.apple.notificationcenterui") and any(w["width"] >= wide - 2 for wide, _ in screens)


def covering(pid):
    """A window of others over a whole screen, above the usual ones: who has it, or None."""
    there = on_screen()
    for w in there["windows"]:
        if w["layer"] > 0 and w["pid"] != int(pid) and not lets_through(w, there["screens"]):
            if any(w["width"] >= wide - 2 and w["height"] >= high - 40 for wide, high in there["screens"]):
                return f"{w['owner']} ({w['pid']}), layer {w['layer']}"
    return None


def under(x, y):
    """Whose window a click at this point of the screen would land on: its number and name."""
    there = on_screen()
    for w in there["windows"]:
        if not lets_through(w, there["screens"]) and w["left"] <= x < w["left"] + w["width"] and w["top"] <= y < w["top"] + w["height"]:
            return w["pid"], w["owner"]
    return 0, "nothing"


def check(pid, at=None):
    """Ends the test where the program in front is not `pid`, where the keys would go to another, or where one lies over it.
    `at`: the point of the screen that is clicked next; the uppermost window there has to be `pid`'s, too."""
    number, name = in_front()
    if number != int(pid):
        raise NotOurs(f"STOPPED before a click: in front is {name} ({number}), not ours ({pid})")
    keys = has_keys()
    if keys != int(pid):
        raise NotOurs(f"STOPPED before a click: the keys would go to {keys}, not ours ({pid}), though {name} is in front")
    over = covering(pid)
    if over:
        raise NotOurs(f"STOPPED before a click: {over} lies over the whole screen")
    if at is not None:
        whose, called = under(*at)
        if whose != int(pid):
            raise NotOurs(f"STOPPED before a click: at {at} is a window of {called} ({whose}), not ours ({pid})")


def named(key, modifiers=""):
    """`r`, `R`, 15 or `Alt+Shift+R`, and the modifiers as words or as mt's letters (s c o t): what is pressed."""
    if isinstance(key, str) and "+" in key[1:-1]:
        *more, key = key.split("+")
        modifiers = " ".join([*more, *([modifiers] if isinstance(modifiers, str) else modifiers)])
    words = modifiers if not isinstance(modifiers, str) else modifiers.replace("+", " ").replace(",", " ").split()
    words = [w.lower() for w in words]
    if len(words) == 1 and words[0] not in MODIFIERS:
        words = list(words[0])
    unknown = [w for w in words if w not in MODIFIERS]
    if unknown:
        raise NotOurs(f"STOPPED: no such modifier: {unknown}")
    code = int(key) if str(key).isdigit() and len(str(key)) > 1 or isinstance(key, int) else None
    return CODES.get(code, str(key).lower()) if code is not None else str(key).lower(), frozenset(MODIFIERS[w] for w in words)


def may_press(key, modifiers=""):
    """Ends the test where this key is one that another program takes everywhere."""
    what = named(key, modifiers)
    if what in TAKEN:
        raise NotOurs(f"STOPPED, not pressed: {'+'.join([*sorted(what[1]), what[0]])} is taken by {TAKEN[what]} on this Mac. Try it on GitHub's Windows")


@contextlib.contextmanager
def pressing(pid, key, modifiers=""):
    """Around one key: it is none that others take, the keys go to `pid` before it, and still do after it."""
    may_press(key, modifiers)
    check(pid)
    yield
    time.sleep(0.15)
    now = has_keys()
    if now != int(pid):
        name, held = named(key, modifiers)
        raise NotOurs(f"STOPPED: after {'+'.join([*sorted(held), name])} the keys go to {now}, not ours ({pid}) any more")


def seen():
    """The programs of OTHERS that have their windows open: bundle identifiers."""
    said = system_events("get bundle identifier of (every process whose visible is true and background only is false)")
    return [one for one in said.split(", ") if one.startswith(OTHERS)]


def show(bundle, on):
    system_events(f'set visible of (every process whose bundle identifier is "{bundle}") to {"true" if on else "false"}')


@contextlib.contextmanager
def ours():
    if not os.environ.get("PL_OWNER"):
        raise NotOurs("STOPPED: run it under pointer_lock.sh")
    hidden = seen()
    try:
        for one in hidden:
            show(one, False)
        left = seen()
        if left:
            raise NotOurs(f"STOPPED: these do not hide: {left}")
        print("hidden for the test:", hidden or "nothing", flush=True)
        yield
    finally:
        for one in hidden:
            try:
                show(one, True)
            except NotOurs as e:
                print("not shown again:", one, e, flush=True)


# A way of its own while this Mac's screen is locked (the leader, 12-30 02:3x, for measuring After Effects; other groups ask first). Nobody is in
# front then, so `pressing` always stops. A key goes to one process alone (CGEventPostToPid) and to nothing else on the Mac.
LOCKED_KEYS = {"u": 32, "m": 46, "e": 14, "a": 0, "left": 123, "right": 124, "down": 125, "up": 126}
AECTL = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ae", "aectl")


def locked():
    """Whether the screen is locked, as the window server says it now."""
    import ctypes
    app = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")
    app.CGSessionCopyCurrentDictionary.restype = app.CFStringCreateWithCString.restype = app.CFDictionaryGetValue.restype = ctypes.c_void_p
    app.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
    app.CFDictionaryGetValue.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    app.CFBooleanGetValue.argtypes = app.CFRelease.argtypes = [ctypes.c_void_p]
    session = app.CGSessionCopyCurrentDictionary()
    if not session:
        return False
    name = app.CFStringCreateWithCString(None, b"CGSSessionScreenIsLocked", 0x08000100)
    value = app.CFDictionaryGetValue(session, name)
    said = bool(value and app.CFBooleanGetValue(value))
    app.CFRelease(name)
    app.CFRelease(session)
    return said


class LockedAe:
    """After Effects on the locked screen: `press("u")`. Made once for a session, it looks whose After Effects this is; before every key it looks
    whether the screen is still locked and the process still that one. `opened()` tells the project's file, asked for again by `project()`."""

    def __init__(self, pid, opened):
        self.pid, self.opened = int(pid), opened
        lock = os.path.join(os.environ.get("BAE_AE_LOCK_DIR", "/private/tmp/bae-locks"), "ae.lock", "owner")
        mine = os.environ.get("BAE_AE_LOCK_OWNER")
        if not mine or not os.path.exists(lock) or open(lock).read().strip() != mine:
            raise NotOurs("STOPPED: not under `aectl lock`")
        said = json.loads(subprocess.run([AECTL, "status"], capture_output=True, text=True, timeout=30).stdout)
        if said.get("pid") != self.pid or not said.get("owned_by_aectl"):
            raise NotOurs(f"STOPPED: {pid} is not the After Effects that aectl started: {said.get('pid')}")
        self.project()

    def project(self):
        """Ends the test where the open project is not one of the test's own, in a folder /private/tmp/bae-…"""
        path = os.path.realpath(str(self.opened()).strip())
        if not path.startswith("/private/tmp/bae-"):
            raise NotOurs(f"STOPPED: the open project is not the test's own: {path}")

    def press(self, key):
        """One key without modifiers, down and up; the time it was sent."""
        import ctypes
        code = LOCKED_KEYS.get(str(key).lower())
        if code is None:
            raise NotOurs(f"STOPPED, not pressed: {key} is none of {sorted(LOCKED_KEYS)}")
        name = subprocess.run(["ps", "-o", "comm=", "-p", str(self.pid)], capture_output=True, text=True).stdout.strip()
        if os.path.basename(name) != "After Effects":
            raise NotOurs(f"STOPPED: {self.pid} is {name or 'gone'}")
        if not locked():
            raise NotOurs("STOPPED: the screen is not locked (any more)")
        app = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")
        app.CGEventCreateKeyboardEvent.restype = ctypes.c_void_p
        app.CGEventCreateKeyboardEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint16, ctypes.c_bool]
        app.CGEventSetFlags.argtypes = [ctypes.c_void_p, ctypes.c_uint64]
        app.CGEventPostToPid.argtypes = [ctypes.c_int32, ctypes.c_void_p]
        app.CFRelease.argtypes = [ctypes.c_void_p]
        sent = time.monotonic()
        for down in (True, False):
            event = app.CGEventCreateKeyboardEvent(None, code, down)
            app.CGEventSetFlags(event, 0)
            app.CGEventPostToPid(self.pid, event)
            app.CFRelease(event)
            time.sleep(0.02)
        return sent
