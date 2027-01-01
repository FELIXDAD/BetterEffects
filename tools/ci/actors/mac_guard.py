"""Hosted native window only. No desktop input."""
import contextlib
import json
import os
import subprocess
import time

OTHERS = ("com.electron.lark", "com.bytedance.", "com.larksuite.", "com.tencent.", "com.google.Chrome", "com.apple.Safari", "com.microsoft.edgemac",
          "org.mozilla.", "company.thebrowser.", "com.brave.", "com.apple.mail", "com.apple.MobileSMS", "com.microsoft.teams", "com.tinyspeck.", "ru.keepcoder.")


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
