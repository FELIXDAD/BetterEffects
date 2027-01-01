"""BAE 0.2.18 guest acceptance on an operator-provided private Windows desktop."""
import argparse
import ctypes as C
from ctypes import wintypes as W
from datetime import datetime, timezone
import ipaddress
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import threading
import time
from typing import NamedTuple


class Stop(Exception):
    """Only raise with fixed labels. Never include a path, input or UI text."""


def need(ok, reason):
    if not ok:
        raise Stop(reason)


class Invitation(NamedTuple):
    raw: str
    project: str
    pin: str
    address: str


def load_invite(path, expected, *, office=True):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and
         not getattr(info, "st_file_attributes", 0) & 0x400 and
         0 < info.st_size <= 1024, "invitation-file")
    raw = path.read_bytes().decode("ascii").rstrip("\r\n")
    match = re.fullmatch(
        r"https://rimlight\.studio/join#v=1&project=([A-Za-z0-9_-]{1,64})"
        r"&fp=([0-9a-f]{64})&ticket=[0-9a-f]{64}&via=([0-9.]+):7341", raw)
    need(match, "unexpected-invitation")
    project, pin, host = match.groups()
    addr = ipaddress.IPv4Address(host)
    need(str(addr) == expected, "wrong-destination")
    if office:
        need(addr in ipaddress.ip_network("100.64.0.0/10"), "not-tailscale")
    else:
        need(addr.is_private and not addr.is_loopback and not addr.is_unspecified,
             "not-a-private-test-host")
    return Invitation(raw, project, pin, host + ":7341")


def emit(step):
    print(step, flush=True)


def bind(lib, name, result, *args):
    fn = getattr(lib, name)
    fn.restype, fn.argtypes = result, args
    return fn


def setup():
    global U, K, G, E, VISIT, Image, Automation, COMError
    U, K, G, E = (C.WinDLL(n, use_last_error=True) for n in
                  ("user32", "kernel32", "gdi32", "wevtapi"))
    ptr, dword, handle, hwnd = C.c_void_p, W.DWORD, W.HANDLE, W.HWND
    VISIT = C.WINFUNCTYPE(W.BOOL, hwnd, W.LPARAM)
    bind(U, "SetProcessDpiAwarenessContext", W.BOOL, ptr)(C.c_void_p(-4))
    bind(U, "CreateWindowExW", hwnd, dword, W.LPCWSTR, W.LPCWSTR, dword,
         C.c_int, C.c_int, C.c_int, C.c_int, hwnd, handle, handle, ptr)
    bind(U, "EnumWindows", W.BOOL, VISIT, W.LPARAM)
    bind(U, "EnumDesktopWindows", W.BOOL, handle, VISIT, W.LPARAM)
    bind(U, "IsWindowVisible", W.BOOL, hwnd)
    bind(U, "GetWindowThreadProcessId", dword, hwnd, ptr)
    bind(U, "GetWindowTextW", C.c_int, hwnd, W.LPWSTR, C.c_int)
    bind(U, "GetClassNameW", C.c_int, hwnd, W.LPWSTR, C.c_int)
    bind(U, "GetClientRect", W.BOOL, hwnd, ptr)
    bind(U, "ClientToScreen", W.BOOL, hwnd, ptr)
    bind(U, "PostMessageW", W.BOOL, hwnd, W.UINT, W.WPARAM, W.LPARAM)
    bind(U, "GetMenu", handle, hwnd)
    bind(U, "GetSubMenu", handle, handle, C.c_int)
    bind(U, "GetMenuItemCount", C.c_int, handle)
    bind(U, "GetMenuItemID", W.UINT, handle, C.c_int)
    bind(U, "GetMenuStringW", C.c_int, handle, W.UINT, W.LPWSTR, C.c_int, W.UINT)
    bind(U, "GetMenuState", W.UINT, handle, W.UINT, W.UINT)
    bind(U, "GetLastInputInfo", W.BOOL, ptr)
    bind(U, "GetThreadDesktop", handle, dword)
    bind(U, "OpenInputDesktop", handle, dword, W.BOOL, dword)
    bind(U, "CloseDesktop", W.BOOL, handle)
    bind(U, "GetUserObjectInformationW", W.BOOL, handle, C.c_int, ptr, dword, ptr)
    bind(K, "GetCurrentThreadId", dword)
    bind(K, "WTSGetActiveConsoleSessionId", dword)
    bind(K, "ProcessIdToSessionId", W.BOOL, dword, ptr)
    bind(K, "GlobalMemoryStatusEx", W.BOOL, ptr)
    bind(K, "CreateToolhelp32Snapshot", handle, dword, dword)
    bind(K, "Process32FirstW", W.BOOL, handle, ptr)
    bind(K, "Process32NextW", W.BOOL, handle, ptr)
    bind(K, "CloseHandle", W.BOOL, handle)
    bind(E, "EvtQuery", handle, handle, W.LPCWSTR, W.LPCWSTR, dword)
    bind(E, "EvtNext", W.BOOL, handle, dword, ptr, dword, dword, ptr)
    bind(E, "EvtClose", W.BOOL, handle)
    bind(U, "GetDC", handle, hwnd)
    bind(U, "ReleaseDC", C.c_int, hwnd, handle)
    bind(U, "PrintWindow", W.BOOL, hwnd, handle, W.UINT)
    bind(G, "CreateCompatibleDC", handle, handle)
    bind(G, "CreateDIBSection", handle, handle, ptr, W.UINT, ptr, handle, dword)
    bind(G, "SelectObject", handle, handle, handle)
    bind(G, "DeleteObject", W.BOOL, handle)
    bind(G, "DeleteDC", W.BOOL, handle)
    bind(G, "GdiFlush", W.BOOL)
    # A new, empty private desktop may have no HWND to enumerate yet.
    # This never-shown, non-activating STATIC belongs to the monitor. It
    # lives for the process lifetime, takes no input and receives no posts.
    anchor = U.CreateWindowExW(0x08000080, "STATIC", "", 0x80000000,
                                0, 0, 1, 1, None, None, None, None)
    need(anchor and owner(anchor) == os.getpid() and not U.IsWindowVisible(anchor),
         "desktop-marker")
    from PIL import Image
    import comtypes.client
    from comtypes import COMError
    comtypes.client.GetModule("UIAutomationCore.dll")
    from comtypes.gen import UIAutomationClient as A
    Automation = comtypes.client.CreateObject(
        "{ff48dba4-60ef-4201-aa87-54103eef594e}", interface=A.IUIAutomation)


def owner(hwnd):
    pid = W.DWORD()
    U.GetWindowThreadProcessId(hwnd, C.byref(pid))
    return pid.value


def windows(desktop=None):
    result = []

    @VISIT
    def visit(hwnd, _):
        if U.IsWindowVisible(hwnd):
            result.append(hwnd)
        return True
    C.set_last_error(0)
    ok = U.EnumDesktopWindows(desktop, visit, 0) if desktop else U.EnumWindows(visit, 0)
    need(ok, "window-enumeration-" + str(C.get_last_error()))
    return result


class Proc(C.Structure):
    _fields_ = [("size", W.DWORD), ("uses", W.DWORD), ("pid", W.DWORD),
                ("heap", C.c_size_t), ("module", W.DWORD), ("threads", W.DWORD),
                ("parent", W.DWORD), ("priority", W.LONG), ("flags", W.DWORD),
                ("name", W.WCHAR * 260)]


def other_processes(allowed):
    snap = K.CreateToolhelp32Snapshot(2, 0)
    need(snap and snap != C.c_void_p(-1).value, "process-snapshot")
    try:
        p = Proc()
        p.size = C.sizeof(p)
        need(K.Process32FirstW(snap, C.byref(p)), "process-list")
        while True:
            if p.name.casefold() in ("bae.exe", "bettereffects.exe", "bae-hub.exe"):
                need(p.pid in allowed, "other-bae-running")
            if p.name.casefold() in ("firewallcontrolpanel.exe", "firewallux.exe"):
                raise Stop("firewall")
            if not K.Process32NextW(snap, C.byref(p)):
                need(C.get_last_error() == 18, "process-list-incomplete")
                break
    finally:
        K.CloseHandle(snap)


def desktop_name(h):
    name, size = C.create_unicode_buffer(256), W.DWORD()
    need(h and U.GetUserObjectInformationW(h, 2, name, C.sizeof(name), C.byref(size)),
         "desktop-query")
    return name.value.casefold()


def last_input():
    value = (W.DWORD * 2)(8, 0)
    need(U.GetLastInputInfo(value), "input-query")
    return value[1]


def private_desktop():
    session = W.DWORD()
    need(K.ProcessIdToSessionId(os.getpid(), C.byref(session)) and
         session.value == K.WTSGetActiveConsoleSessionId(), "console-session")
    mine = desktop_name(U.GetThreadDesktop(K.GetCurrentThreadId()))
    active = U.OpenInputDesktop(0, False, 1)
    need(active, "input-desktop")
    try:
        need(mine not in ("default", "winlogon", "disconnect", desktop_name(active)),
             "private-desktop-required")
        firewall(active)
    finally:
        U.CloseDesktop(active)


def graphics(date):
    providers = " or ".join("Provider[@Name='%s']" % item for item in
                            ("Display", "nvlddmkm", "Microsoft-Windows-DxgKrnl"))
    query = ("*[System[(" + providers + ") and (Level=1 or Level=2 or Level=3) "
             "and TimeCreated[@SystemTime >= '" + date + "']]]")
    log = E.EvtQuery(None, "System", query, 0x201)
    need(log, "graphics-log")
    try:
        event, count = W.HANDLE(), W.DWORD()
        if E.EvtNext(log, 1, C.byref(event), 1000, 0, C.byref(count)):
            E.EvtClose(event)
            raise Stop("graphics-driver")
        need(C.get_last_error() == 259, "graphics-log-read")
    finally:
        E.EvtClose(log)


def available():
    # MEMORYSTATUSEX.ullAvailPageFile is the remaining commit allowance.
    mem = (C.c_ulonglong * 8)()
    mem[0] = C.sizeof(mem)
    need(K.GlobalMemoryStatusEx(mem), "memory-query")
    return mem[4]


def firewall(desktop=None):
    text, kind = C.create_unicode_buffer(512), C.create_unicode_buffer(128)
    for h in windows(desktop):
        text.value = kind.value = ""
        U.GetWindowTextW(h, text, len(text))
        U.GetClassNameW(h, kind, len(kind))
        if ((not desktop and kind.value == "#32770") or any(word in text.value.casefold() for word in
                ("firewall", "防火墙", "安全警报", "windows 安全", "windows security",
                 "ファイアウォール", "windows セキュリティ"))):
            raise Stop("firewall-or-native-dialog")


class Guard:
    def __init__(self, *, office=True):
        need(office or os.environ.get("GITHUB_ACTIONS") == "true", "requires-operator-guard")
        self.office, self.current = office, None
        self.done = threading.Event()
        self.lock = threading.Lock()
        self.error = None
        self.start = datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
        self.deadline = time.monotonic() + 900
        if office:
            private_desktop()
            self.last = last_input()
            need(available() >= 30 * 1024**3, "commit-low")
            other_processes(set())
            graphics(self.start)
        firewall()
        self.thread = threading.Thread(target=self.monitor, daemon=True)
        self.thread.start()

    def check(self):
        if self.error:
            raise Stop(self.error)
        need(time.monotonic() < self.deadline, "time-limit")
        if self.office:
            need(last_input() == self.last, "user-input")
            need(available() >= 30 * 1024**3, "commit-low")

    def monitor(self):
        tick = 0
        try:
            while not self.done.wait(.10):
                self.check()
                firewall()
                if self.office:
                    with self.lock:
                        p = self.current
                        other_processes({p.pid} if p and p.poll() is None else set())
                    if tick % 5 == 0:
                        private_desktop()
                        graphics(self.start)
                tick += 1
        except BaseException as exc:
            self.error = str(exc) if isinstance(exc, Stop) else "safety-monitor"
            self.close()

    def launch(self, argv, home):
        with self.lock:
            self.check()
            need(self.current is None, "already-running")
            if self.office:
                other_processes(set())
            self.current = subprocess.Popen(
                argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL, cwd=home, env={**os.environ, "BAE_HOME": str(home)})
            return self.current

    def close(self):
        with self.lock:
            p = self.current
            if p is not None and p.poll() is None:
                # The retained process handle cannot be redirected by PID reuse.
                p.terminate()
                p.wait(timeout=8)

    def finish(self):
        self.done.set()
        self.close()
        self.thread.join(timeout=3)
        need(not self.thread.is_alive(), "monitor-timeout")
        self.check()


def bounds(hwnd):
    rect, origin = W.RECT(), W.POINT()
    need(U.GetClientRect(hwnd, C.byref(rect)) and
         U.ClientToScreen(hwnd, C.byref(origin)), "client-bounds")
    return origin.x, origin.y, rect.right, rect.bottom


def capture(hwnd, width, height):
    # Render only the client area of this PID. Never read the desktop.
    need(300 <= width <= 8192 and 200 <= height <= 4320, "window-size")
    dc = U.GetDC(hwnd)
    need(dc, "window-dc")
    target = bmp = old = None
    try:
        target = G.CreateCompatibleDC(dc)
        need(target, "drawing-dc")
        header, data = (C.c_int32 * 10)(40, width, -height, 1 + (32 << 16)), C.c_void_p()
        bmp = G.CreateDIBSection(dc, header, 0, C.byref(data), None, 0)
        need(bmp and data.value, "bitmap")
        old = G.SelectObject(target, bmp)
        need(old and U.PrintWindow(hwnd, target, 3) and G.GdiFlush(), "capture")
        return Image.frombytes("RGB", (width, height),
                               C.string_at(data, width * height * 4), "raw", "BGRX")
    finally:
        if old:
            G.SelectObject(target, old)
        if bmp:
            G.DeleteObject(bmp)
        if target:
            G.DeleteDC(target)
        U.ReleaseDC(hwnd, dc)


class Control(NamedTuple):
    text: str
    rect: tuple
    enabled: bool
    kind: int
    focus: bool

    def center(self):
        x1, y1, x2, y2 = self.rect
        return (x1 + x2) // 2, (y1 + y2) // 2


def norm(name):
    return name.replace("&", "").replace("…", "...").split("\t")[0].strip().rstrip(".")


def matches(rows, label):
    return [r for r in rows if norm(r.text) == norm(label)]


def single(rows, label, active=True):
    found = [r for r in matches(rows, label) if r.enabled or not active]
    return found[0] if len(found) == 1 else None


def shared(rows):
    return next((r for r in rows if re.fullmatch(r"Shared( · [0-9]+ online)?", r.text)), None)


def disconnected(rows):
    return next((r for r in rows if re.fullmatch(
        r"The hub (is not responding|cannot be reached, retrying in \d+ s)", r.text)), None)


def visible(rows, name):
    return any(r.text == name for r in rows)


REJECTED = "The hub did not accept the token."
NOTICE = "Only join if you know the sender and these destinations."
BLANK = "This invitation is invalid. Ask for a new one."
SAFE = {"Review", "Join", "Cancel", "Open Project", "Check Again", "Can Edit", "OK",
        "Manage team", "Remove", "Remove...", "Connect Manually...", "Paste Invitation...",
        "Create Invitation", "Refresh", "Stop Sharing", "Manage Members", "Done",
        "No invited members yet.", "New Composition...", "Composition Name:", REJECTED,
        "M-A", "M-B", "W-B", "W-C", "M-D", "W-X", "Keep All"}


class App:
    def __init__(self, guard, exe, home, shots, guest=True, reuse=False):
        self.guard, self.home, self.shots = guard, home, shots
        self.step, self.hwnd, self.index = "launch", None, 0
        guard.check()
        if not reuse:
            home.mkdir(exist_ok=True)
            need(not any(home.iterdir()), "settings-not-empty")
            (home / "config").mkdir()
            prefs = {"kind": "bae-preferences", "version": 1, "data": {
                "startup_repair.enable_home_screen": False, "appearance.language": "en",
                "previews.cache_frames_when_idle": False, "agent.mcp_endpoint": False,
                "updates.check_automatically": False, "updates.plug_ins_automatically": False,
                "memory_cpu.performance_level_asked": True, "appearance.show_coachmarks": False}}
            with (home / "config/preferences.json").open("x", encoding="utf-8") as f:
                json.dump(prefs, f)
        shots.mkdir()
        # A deliberately empty URL opens the focused entry form without ever
        # asking BAE's Paste Invitation action to read the shared clipboard.
        argv = [str(exe), "--log", "off"]
        if guest:
            argv += ["--", "bae://join#"]
        self.p = guard.launch(argv, home)
        self.request = Automation.CreateCacheRequest()
        for prop in (30005, 30001, 30003, 30008, 30010):
            self.request.AddProperty(prop)
        self.true = Automation.CreateTrueCondition()
        deadline = time.monotonic() + 55
        while time.monotonic() < deadline:
            self.guard.check()
            need(self.p.poll() is None, "startup-exit")
            for h in windows():
                if owner(h) == self.p.pid and U.GetMenu(h):
                    _, _, w, height = bounds(h)
                    if w > 600 and height > 400:
                        self.hwnd = h
                        return
            time.sleep(.15)
        raise Stop("main-window")

    def check(self):
        self.guard.check()
        need(self.p.poll() is None and owner(self.hwnd) == self.p.pid and
             U.IsWindowVisible(self.hwnd), "window-changed")

    def read(self):
        self.check()
        root = Automation.ElementFromHandle(self.hwnd)
        items = root.FindAllBuildCache(4, self.true, self.request)
        x, y, width, height = bounds(self.hwnd)
        rows = []
        for i in range(items.Length):
            item = items.GetElement(i)
            r = item.CachedBoundingRectangle
            rect = (r.left - x, r.top - y, r.right - x, r.bottom - y)
            if r.right > r.left and r.bottom > r.top:
                rows.append(Control(item.CachedName or "", rect, bool(item.CachedIsEnabled),
                                    item.CachedControlType, bool(item.CachedHasKeyboardFocus)))
        return rows

    def wait(self, name, test, limit=22):
        self.step = name
        end = time.monotonic() + limit
        while time.monotonic() < end:
            self.check()
            try:
                rows = self.read()
            except (OSError, COMError):
                time.sleep(.17)
                continue
            result = test(rows)
            if result:
                return result
            time.sleep(.20)
        raise Stop("timeout-" + name)

    def shot(self, stage, row):
        self.step = stage
        self.check()
        need(row and (row.text in SAFE or shared([row]) or disconnected([row])),
             "unapproved-image-region")
        _, _, w, h = bounds(self.hwnd)
        x1, y1, x2, y2 = row.rect
        need(0 <= x1 < x2 <= w and 0 <= y1 < y2 <= h and x2-x1 <= 900 and y2-y1 <= 150,
             "unsafe-crop")
        # Save only a checked non-sensitive control. Never persist full frames,
        # project identifiers, device names, input fields or server details.
        for _ in range(5):
            self.check()
            before = self.read()
            need(row in before, "control-moved")
            img = capture(self.hwnd, w, h)
            part = img.crop(row.rect)
            if max(b-a for a, b in part.getextrema()) >= 20:
                self.check()
                need(row in self.read(), "image-changed")
                self.index += 1
                part.save(self.shots / f"{self.index:02}-{stage}.png")
                emit("PASS " + stage)
                return
            time.sleep(.2)
        raise Stop("blank-window")

    def post(self, msg, w=0, l=0):
        self.check()
        need(U.PostMessageW(self.hwnd, msg, w, l), "post-message")

    def click(self, row):
        need(row and row.enabled, "button-disabled")
        self.check()
        firewall()
        x, y = row.center()
        _, _, w, h = bounds(self.hwnd)
        need(0 <= x < w and 0 <= y < h, "point-outside-window")
        need(row in self.read(), "target-changed")
        point = (y << 16) | x
        self.post(0x200, 0, point)
        time.sleep(.16)
        need(any(r.text == row.text and r.rect == row.rect and r.enabled for r in self.read()),
             "hover-changed-target")
        self.post(0x201, 1, point)
        time.sleep(.08)
        self.post(0x202, 0, point)
        time.sleep(.33)

    def button(self, label, stage, limit=22):
        self.click(self.wait(stage, lambda rows: single(rows, label), limit))

    def menu(self, *trail):
        # A native HMENU is not an egui control. Resolve its current command ID
        # from this window's menu; never click the desktop's menu bar.
        self.check()
        firewall()
        menu = U.GetMenu(self.hwnd)
        for i, label in enumerate(trail):
            options = []
            for pos in range(U.GetMenuItemCount(menu)):
                text = C.create_unicode_buffer(256)
                U.GetMenuStringW(menu, pos, text, len(text), 0x400)
                if norm(text.value) == norm(label):
                    options.append(pos)
            need(len(options) == 1, "missing-native-menu")
            pos = options[0]
            need(not U.GetMenuState(menu, pos, 0x400) & 3, "menu-disabled")
            if i + 1 < len(trail):
                menu = U.GetSubMenu(menu, pos)
                need(menu, "missing-native-submenu")
        item = U.GetMenuItemID(menu, pos)
        need(0 < item < 0xf000, "menu-id")
        self.post(0x111, item)
        time.sleep(.34)

    def write(self, value):
        self.check()
        firewall()
        # Pair each WM_CHAR with a non-printing, unassigned virtual key.
        # Windows must not also translate a layout-dependent glyph for it.
        for ch in value:
            self.check()
            post, h = U.PostMessageW, self.hwnd
            ok = (post(h, 0x100, 0xfc, 1) and post(h, 0x102, ord(ch), 1)
                  and post(h, 0x101, 0xfc, 0xc0000001))
            need(ok, "text-input")
        time.sleep(.5)

    def enter(self):
        self.post(0x100, 13, 0x001c0001)
        self.post(0x101, 13, 0xc01c0001)
        time.sleep(.7)

    def add(self, name):
        self.step = "create-" + name
        need(not visible(self.read(), name), "unexpected-existing-composition")
        self.menu("Composition", "New Composition")
        ready = self.wait("composition-name", lambda rows: (
            single(rows, "OK") if (matches(rows, "Composition Name:") or matches(rows, "Composition Name")) and
            any(r.focus and r.kind == 50004 for r in rows) else None))
        self.shot("new-" + name, ready)
        self.write(name)
        self.button("OK", "accept-composition")
        self.shot("created-" + name, self.wait("check-" + name, lambda rows: next(
            (r for r in rows if r.text == name and r.rect[3]-r.rect[1] < 80), None)))

    def entries(self):
        path = self.home / "config/teams.json"
        if not path.exists():
            return None
        return json.loads(path.read_text(encoding="utf-8"))["data"]["teams"]

    def team(self, invitation):
        teams = self.entries()
        need(teams is not None and len(teams) == 1, "unexpected-team-count")
        team = teams[0]
        peer = team["place"]["Secure"]
        need(team["project"] == invitation.project and team["key"] and
             not peer.get("hosted") and not peer.get("managed") and
             peer["fingerprint"] == invitation.pin and
             peer["addresses"] == [invitation.address], "wrong-saved-team")
        return team["name"]

    def remove(self, invitation):
        self.step = "check-team"
        name = self.team(invitation)
        self.menu("File", "Collaborate", "Teams")
        more = self.wait("team-menu", lambda rows: single(rows, "Manage team")
                         if visible(rows, name) else None)
        self.shot("team-selected", more)
        self.click(more)
        self.button("Remove...", "remove-local-entry")
        prompt = f"Remove “{name}” from this computer? The project stays in place."
        action = self.wait("confirm-team", lambda rows: single(rows, "Remove")
                           if visible(rows, prompt) else None)
        self.shot("remove-this-team", action)
        need(self.team(invitation) == name, "team-changed")
        self.click(action)
        blank = self.wait("clear-team", lambda rows: single(rows, "Connect Manually...")
                          if self.entries() == [] and not matches(rows, "Manage team") else None)
        self.shot("team-removed", blank)

    def review(self, inv):
        def form(rows, empty):
            cancel = single(rows, "Cancel")
            if not cancel or visible(rows, BLANK) != empty:
                return None
            buttons = [r for r in rows if r.text == "Review" and
                       abs(r.center()[1] - cancel.center()[1]) < 8]
            if len(buttons) == 1 and (empty or buttons[0].enabled):
                return buttons[0]
            return None

        def confirmed(rows):
            display = "Server Key  " + inv.pin[:12] + "…" + inv.pin[-12:]
            if not (visible(rows, inv.project) and visible(rows, inv.address)
                    and visible(rows, display) and visible(rows, NOTICE)):
                return None
            return single(rows, "Join")

        self.wait("empty-entry", lambda rows: form(rows, True) if any(
            r.focus and r.kind == 50004 for r in rows) else None, 45)
        self.shot("empty-entry", single(self.read(), "Cancel"))
        self.write(inv.raw)
        review = self.wait("typed-invitation", lambda rows: form(rows, False), 9)
        self.shot("review-available", review)
        self.click(review)
        self.shot("identity-confirmed", self.wait("check-destination", confirmed))
        need(self.entries() is None, "connected-before-review")
        self.enter()
        join = self.wait("enter-does-not-connect", confirmed, 4)
        need(self.entries() is None, "enter-connected")
        self.shot("enter-did-not-connect", join)
        return join

    def join(self, inv):
        self.click(self.review(inv))
        def ready(rows):
            need(not visible(rows, "Skip and Open"), "setup-incomplete")
            if visible(rows, "Can Edit") and visible(rows, inv.project) and matches(rows, "Check Again"):
                return single(rows, "Open Project")
        button = self.wait("getting-ready", ready, 45)
        self.shot("ready-to-edit", button)
        self.click(button)
        status = self.wait("first-sync", lambda rows: shared(rows) if visible(rows, "M-A")
                           and self.entries() else None, 42)
        self.team(inv)
        self.shot("M-A-received", status)
        # A fresh shared project asks both editors about retention. Only
        # accept the non-destructive option on this exact test project.
        def first_history(rows):
            if (visible(rows, "M-A") and visible(rows, "Keep Edit History")
                    and visible(rows, "Keep each edit for this long, then keep only versions.")
                    and single(rows, "OK")):
                return single(rows, "Keep All")
        keep = self.wait("first-history", first_history, 15)
        self.shot("keep-every-edit", keep)
        self.click(keep)
        self.wait("history-accepted", lambda rows: shared(rows) if visible(rows, "M-A")
                  and not matches(rows, "Keep All") and not matches(rows, "OK") else None)


def walk(app, inv, relay=emit):
    app.join(inv)
    app.add("W-B")
    relay("WAIT owner observed W-B and created M-B")
    first = ("M-A", "W-B", "M-B")
    app.shot("M-B-received", app.wait("M-B", lambda rows: shared(rows)
             if all(visible(rows, s) for s in first) else None, 150))
    relay("WAIT owner quit BAE")
    app.shot("host-offline", app.wait("host-offline", disconnected, 150))
    app.add("W-C")
    relay("WAIT owner reopen original team, observe W-C and create M-D")
    five = (*first, "W-C", "M-D")
    online = app.wait("reconnect", lambda rows: shared(rows) if all(
        visible(rows, s) for s in five) else None, 160)
    app.shot("reconnected-with-five-comps", online)
    relay("WAIT owner revoke only this device")
    denied = app.wait("revoked", lambda rows: single(rows, REJECTED, False), 150)
    app.shot("removed-by-owner", denied)
    app.add("W-X")
    relay("WAIT owner create M-Y and watch for W-X")
    end = time.monotonic() + 31
    while time.monotonic() < end:
        rows = app.read()
        need(visible(rows, REJECTED) and not shared(rows) and
             not visible(rows, "M-Y") and visible(rows, "W-X"), "revocation-check")
        time.sleep(.38)
    app.shot("still-disconnected", single(app.read(), REJECTED, False))
    app.remove(inv)
    relay("PASS guest local team removed; compare credential inventories")


def local_dir(path):
    info = path.lstat()
    need(stat.S_ISDIR(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
         "unexpected-directory")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", required=True, type=Path)
    parser.add_argument("--ops-approved", action="store_true")
    args = parser.parse_args()
    guard = None
    app = None
    try:
        need(os.name == "nt" and args.ops_approved, "operator-clearance")
        root = Path(__file__).absolute().parent
        need(root.name.casefold() == "bae-perf-018" and root.parent.name.casefold() == "aitemp" and
             root.parent.parent == Path("D:/"), "run-folder")
        local_dir(root.parent)
        local_dir(root)
        home, shots = root / "share", root / "share-shots"
        if home.exists():
            local_dir(home)
            need(not any(home.iterdir()), "settings-in-use")
        need(not shots.exists(), "evidence-exists")
        exe = args.exe.resolve(strict=True)
        need(exe.name.casefold() == "bae.exe" and exe.is_file() and exe.drive.casefold() in
             ("d:", "e:"), "candidate")
        setup()
        guard = Guard()
        host = (root / "share-peer.txt").read_text(encoding="ascii").strip()
        file = root / "share-invite.txt"
        invitation = load_invite(file, host)
        file.unlink()
        emit("PASS validated single private destination and consumed invitation file")
        app = App(guard, exe, home, shots)
        walk(app, invitation)
        guard.finish()
        guard = None
        emit("PASS guest done")
        return 0
    except BaseException as exc:
        why = str(exc) if isinstance(exc, Stop) else type(exc).__name__
        if guard and guard.error:
            why = guard.error
        emit("STOP " + (app.step if app else "preflight") + " " + why)
        return 1
    finally:
        if guard:
            guard.done.set()
            guard.close()


if __name__ == "__main__":
    sys.exit(main())
