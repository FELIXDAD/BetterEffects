"""What After Effects leaves on the clipboard for other programs, and what it takes from it (Windows).

    python clipboard.py copy --out OUT [--ae PATH_TO_AFTERFX] [--front]
    python clipboard.py paste --out ...         the other half: an AE that did not copy pastes it
    python clipboard.py look NAME --out ...     what is there now (copied by hand in Premiere, say)
    python clipboard.py put-back --out ...      the user's clipboard, after a run that was cut off

`copy` and `paste` take about a minute each and need AE closed. They keep the user's clipboard and put
it back. `copy` starts AE and copies each kind of layer in a project of its own; `paste` starts another
AE and has it paste what the first one left for others. They wait until nobody has used the computer for
3 minutes and stop as soon as somebody does. `report-*.json` has the names of the formats, their sizes
and how they are built, none of what is in them; that is in `raw\\`, which stays on that computer.
"""

import argparse
import ctypes as C
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import zlib
from ctypes import wintypes as W
from pathlib import Path

HERE = Path(__file__).resolve().parent
AE = str(Path(os.environ.get("ProgramFiles", "")) / "Adobe" / "Adobe After Effects 2026" / "Support Files" / "AfterFX.exe")
# Not memory: pictures the system makes of others here, and what the owner draws.
HANDLES = {2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E}
STANDARD = {1: "CF_TEXT", 2: "CF_BITMAP", 3: "CF_METAFILEPICT", 7: "CF_OEMTEXT", 8: "CF_DIB",
            9: "CF_PALETTE", 13: "CF_UNICODETEXT", 14: "CF_ENHMETAFILE", 15: "CF_HDROP",
            16: "CF_LOCALE", 17: "CF_DIBV5"}
# Windows makes these of others: of no use to keep.
MADE = {1, 2, 7, 16}

if os.name == "nt":
    U = C.WinDLL("user32", use_last_error=True)
    K = C.WinDLL("kernel32", use_last_error=True)
    for f, result, args in (
        (U.GetClipboardData, C.c_void_p, [W.UINT]),
        (U.SetClipboardData, C.c_void_p, [W.UINT, C.c_void_p]),
        (U.OpenClipboard, W.BOOL, [W.HWND]),
        (U.GetClipboardOwner, W.HWND, []),
        (U.CreateWindowExW, W.HWND, [W.DWORD, W.LPCWSTR, W.LPCWSTR, W.DWORD, C.c_int, C.c_int, C.c_int,
                                     C.c_int, W.HWND, W.HMENU, W.HINSTANCE, C.c_void_p]),
        (U.SwitchToThisWindow, None, [W.HWND, W.BOOL]),
        (K.GlobalAlloc, C.c_void_p, [W.UINT, C.c_size_t]),
        (K.GlobalLock, C.c_void_p, [C.c_void_p]),
        (K.GlobalUnlock, W.BOOL, [C.c_void_p]),
        (K.GlobalSize, C.c_size_t, [C.c_void_p]),
        (K.GetTickCount, W.DWORD, []),
    ):
        f.restype, f.argtypes = result, args


class LastInput(C.Structure):
    _fields_ = [("size", W.UINT), ("tick", W.DWORD)]


def last_input():
    """When somebody last used the mouse or the keyboard, and how many seconds ago that was."""
    last = LastInput(C.sizeof(LastInput))
    U.GetLastInputInfo(C.byref(last))
    return last.tick, ((K.GetTickCount() - last.tick) & 0xFFFFFFFF) / 1000


class Desk:
    """A small window of this program: it opens the clipboard, and is in front instead of AE."""

    def __init__(self):
        self.window = U.CreateWindowExW(0, "Static", "BAE clipboard", 0x10CF0000, 40, 40, 360, 90,
                                        None, None, None, None)
        self.moves, self.since = False, None

    def alone(self, seconds=180, longest=1800):
        """Waits until nobody has used the computer for a while; from then on `turn` stops when somebody does."""
        end = time.time() + longest
        while last_input()[1] < seconds:
            if time.time() > end:
                raise SystemExit("somebody is using this computer")
            time.sleep(5)
        self.since = last_input()[0]

    def turn(self, seconds):
        """Lets the window answer the system while this waits."""
        if self.since is not None and last_input()[0] != self.since:
            self.since = None
            raise RuntimeError("somebody uses the computer: stopped")
        end, message = time.time() + seconds, W.MSG()
        while time.time() < end:
            while U.PeekMessageW(C.byref(message), None, 0, 0, 1):
                U.TranslateMessage(C.byref(message))
                U.DispatchMessageW(C.byref(message))
            time.sleep(0.02)

    def front(self, window=None):
        if self.moves:
            U.SwitchToThisWindow(window or self.window, True)
            self.turn(0.6)

    def open(self):
        for _ in range(300):
            if U.OpenClipboard(self.window):
                return
            self.turn(0.02)
        raise SystemExit("another program goes on having the clipboard open")

    def read(self, illustrator_too=True):
        """[(name, bytes or None)], in the owner's order, and who the owner is."""
        self.open()
        try:
            owner, kinds, number = program(U.GetClipboardOwner()), [], 0
            while number := U.EnumClipboardFormats(number):
                kinds.append((number, name_of(number)))
            if owner.lower().startswith("illustrator") and not illustrator_too:
                # It makes every kind when it is asked for it, which may take minutes.
                kinds = [k for k in kinds if k[0] == 13 or k[1].startswith("Adobe Illustrator PGF")]
            found = []
            for number, name in kinds:
                data = None
                if number not in HANDLES and (handle := U.GetClipboardData(number)):
                    size, at = K.GlobalSize(handle), K.GlobalLock(handle)
                    if at:
                        data = C.string_at(at, size)
                        K.GlobalUnlock(handle)
                found.append((name, data))
            return found, owner
        finally:
            U.CloseClipboard()

    def put(self, kinds):
        self.open()
        try:
            U.EmptyClipboard()
            for name, data in kinds:
                if data is None:
                    continue
                handle = K.GlobalAlloc(2, max(len(data), 1))
                C.memmove(K.GlobalLock(handle), data, len(data))
                K.GlobalUnlock(handle)
                U.SetClipboardData(number_of(name), handle)
        finally:
            U.CloseClipboard()


def name_of(number):
    if number in STANDARD:
        return STANDARD[number]
    text = C.create_unicode_buffer(256)
    return text.value if U.GetClipboardFormatNameW(number, text, 256) else f"#{number}"


def number_of(name):
    for number, known in STANDARD.items():
        if name == known:
            return number
    return int(name[1:]) if re.fullmatch(r"#\d+", name) else U.RegisterClipboardFormatW(name)


def program(window):
    if not window:
        return ""
    process = W.DWORD()
    U.GetWindowThreadProcessId(window, C.byref(process))
    handle = K.OpenProcess(0x1000, False, process)
    size, path = W.DWORD(1024), C.create_unicode_buffer(1024)
    if handle and K.QueryFullProcessImageNameW(handle, 0, path, C.byref(size)):
        K.CloseHandle(handle)
        return os.path.basename(path.value)
    return ""


def structure(data):
    """How `data` is built: names and counts of its parts, none of its contents."""
    if data is None:
        return {"is": "not read"}
    for coding in ("utf-16-le", "utf-8"):
        try:
            text = data.decode(coding).rstrip("\0").lstrip("\ufeff")
        except UnicodeDecodeError:
            continue
        if text and all(c.isprintable() or c in "\r\n\t" for c in text[:2000]) and ascii_part(text) > 0.5:
            return written(text)
    if data[:4] in (b"RIFX", b"RIFF"):
        counts = {}
        chunks(data[12:], ">" if data[:4] == b"RIFX" else "<", counts)
        return {"is": f"{data[:4].decode()} {data[8:12].decode('latin-1')}", "chunks": counts}
    inside = {m.decode() for m in re.findall(rb"RIFX|RIFF|<\?xml|PK\x03\x04|SQLite|%PDF", data)}
    return {"is": "binary", "starts": data[:16].hex(" "), "has": sorted(inside)}


def ascii_part(text):
    return sum(c < "\x80" for c in text[:2000]) / len(text[:2000])


def written(text):
    if text.lstrip().startswith("<"):
        tags = {}
        for tag in re.findall(r"<([A-Za-z_][\w.:-]*)", text):
            tags[tag] = tags.get(tag, 0) + 1
        return {"is": "XML", "tags": tags}
    if text.lstrip().startswith(("{", "[")):
        return {"is": "JSON", "keys": sorted(set(re.findall(r'"([\w.:-]{1,60})"\s*:', text)))[:200]}
    lines = [line.strip() for line in text.splitlines()]
    return {"is": "text", "lines": len(lines), "headings": [li[:80] for li in lines if li and not re.search(r"\d", li)][:40]}


def chunks(data, order, counts, depth=0):
    at = 0
    while at + 8 <= len(data):
        kind, size = data[at:at + 4], struct.unpack(order + "I", data[at + 4:at + 8])[0]
        body = data[at + 8:at + 8 + size]
        key = kind.decode("latin-1") + (" " + body[:4].decode("latin-1") if kind == b"LIST" else "")
        counts[key] = counts.get(key, 0) + 1
        if kind == b"LIST" and depth < 40:
            chunks(body[4:], order, counts, depth + 1)
        at += 8 + size + size % 2


def keep(folder, kinds):
    folder.mkdir(parents=True, exist_ok=True)
    names = []
    for i, (name, data) in enumerate(kinds):
        names.append(name if data is not None else None)
        if data is not None:
            (folder / f"{i}.bin").write_bytes(data)
    (folder / "names.json").write_text(json.dumps(names), encoding="utf-8")


def kept(folder):
    names = json.loads((folder / "names.json").read_text(encoding="utf-8"))
    return [(name, (folder / f"{i}.bin").read_bytes()) for i, name in enumerate(names) if name]


def summed(kinds, owner):
    return {"owner": owner, "formats": [{"name": name, "bytes": None if data is None else len(data), **structure(data)}
                                        for name, data in kinds]}


def material(folder):
    """A picture, a film of 25 frames and a sound."""
    shutil.copy(HERE / "film.mov", folder)

    def part(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes((y * 4, 80, 255 - y * 4)) * 64 for y in range(64))
    (folder / "still.png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0))
        + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))

    def chunk(kind, data):
        return kind + struct.pack("<I", len(data)) + data + b"\0" * (len(data) % 2)
    tone = b"".join(struct.pack("<h", (i % 100) * 200 - 10000) for i in range(48000))
    (folder / "tone.wav").write_bytes(
        chunk(b"RIFF", b"WAVE" + chunk(b"fmt ", struct.pack("<HHIIHH", 1, 1, 48000, 96000, 2, 16)) + chunk(b"data", tone)))


class Ae:
    """After Effects with in_ae.jsx in it."""

    def __init__(self, exe, desk, folder, does):
        self.desk, self.folder, self.turns = desk, folder, 0
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        material(folder)
        script = f"app.exitAfterLaunchAndEval=false;var BAE_CLIP={{dir:'{folder.as_posix()}',does:'{does}'}};$.evalFile('{(HERE / 'in_ae.jsx').as_posix()}');"
        # `-so`: also while a script of the user's Startup folder runs.
        self.process = subprocess.Popen([exe, "-so", script])
        self.about = self.wait("ready.json", 120)

    def wait(self, name, seconds):
        file, end = self.folder / name, time.time() + seconds
        while time.time() < end:
            if file.exists():
                said = json.loads(file.read_text(encoding="utf-8-sig"))
                if said.get("error"):
                    raise RuntimeError(f"in After Effects: {said['error']}")
                return said
            if self.process.poll() is not None and not running():
                raise RuntimeError("After Effects ended")
            self.desk.turn(0.05)
        raise RuntimeError(f"After Effects does not answer ({name}): look whether it shows a window")

    def do(self, what, seconds=60):
        part = self.folder / "part.txt"
        part.write_text(what)
        part.rename(self.folder / f"go-{self.turns}.txt")
        self.turns += 1
        return self.wait(f"did-{self.turns - 1}.json", seconds)

    def window(self):
        found = []

        def each(window, _):
            process = W.DWORD()
            U.GetWindowThreadProcessId(window, C.byref(process))
            if U.IsWindowVisible(window) and U.GetWindowTextLengthW(window) and program(window).lower() == "afterfx.exe":
                box = W.RECT()
                U.GetWindowRect(window, C.byref(box))
                found.append(((box.right - box.left) * (box.bottom - box.top), window))
            return True
        U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0)
        return max(found)[1] if found else None

    def end(self):
        self.desk.since = None
        self.do("end")
        for _ in range(600):
            if not running():
                return
            self.desk.turn(0.1)
        raise RuntimeError("After Effects does not end: close it by hand")


def running():
    out = subprocess.run(["tasklist", "/fi", "imagename eq AfterFX.exe", "/fo", "csv", "/nh"],
                         capture_output=True, text=True, errors="replace", creationflags=0x08000000).stdout
    return "afterfx.exe" in out.lower()


def copy(exe, out, desk, report):
    raw = out / "raw"
    shutil.rmtree(raw, ignore_errors=True)
    ae = Ae(exe, desk, out / "copy", "copy")
    report["ae"] = {k: ae.about[k] for k in ("version", "language")}
    kinds, report["copied"] = ae.about["kinds"], {}
    try:
        for i, kind in enumerate(kinds):
            desk.put([("BAE nothing", b"0")])
            desk.front(ae.window())
            before = U.GetClipboardSequenceNumber()
            ae.do(f"copy {i}")
            desk.turn(0.2)
            at_once, owner = desk.read()
            changed = U.GetClipboardSequenceNumber() != before
            # Some programs give what they have to others only when one of these comes in front.
            desk.front()
            found, owner_then = desk.read() if desk.moves else (at_once, owner)
            said = {"changed": changed, **summed(found, owner_then)}
            if [n for n, _ in at_once] != [n for n, _ in found]:
                said["before another window was in front"] = summed(at_once, owner)
            keep(raw / f"{i:02}", found)
            desk.front(ae.window())
            said["pasted inside AE"] = ae.do(f"check {i}")["inside"]
            report["copied"][kind] = said
            print(kind, [(f["name"], f["bytes"], f["is"]) for f in said["formats"]], said["pasted inside AE"], flush=True)
    finally:
        ae.end()


def paste(exe, out, desk, report):
    ae = Ae(exe, desk, out / "paste", "paste")
    report["pasted"] = {}
    try:
        sets = [(kind, out / "raw" / f"{i:02}") for i, kind in enumerate(ae.about["kinds"])]
        sets += [(p.name, p) for p in sorted((out / "looked").glob("*")) if (p / "names.json").exists()]
        for kind, folder in sets:
            desk.front()
            desk.put(kept(folder))
            desk.turn(0.3)
            desk.front(ae.window())
            report["pasted"][kind] = ae.do("paste")
            print("pasted", kind, report["pasted"][kind], flush=True)
    finally:
        ae.end()


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("does", choices=["copy", "paste", "look", "put-back"])
    ask.add_argument("name", nargs="?", default="now")
    ask.add_argument("--out", type=Path, required=True)
    ask.add_argument("--ae", default=AE)
    ask.add_argument("--front", action="store_true", help="bring AE and another window to the front in turn")
    a = ask.parse_args()
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    desk, users = Desk(), out / "users"
    if a.does == "put-back":
        desk.put(kept(users))
        shutil.rmtree(users)
        return
    if a.does == "look":
        found, owner = desk.read()
        keep(out / "looked" / a.name, found)
        text = json.dumps(summed(found, owner), indent=1, ensure_ascii=False)
        (out / f"look-{a.name}.json").write_text(text, encoding="utf-8")
        print(text)
        return
    desk.alone()
    desk.moves = a.front
    if running():
        sys.exit("After Effects is open: close it first (this starts its own, and quits it)")
    if users.exists():
        sys.exit("a run was cut off: `put-back` first")
    mine, _ = desk.read(illustrator_too=False)
    mine = [(name, data) for name, data in mine if data is not None and number_of(name) not in MADE]
    secret = any(name == "ExcludeClipboardContentFromMonitorProcessing" for name, _ in mine)
    if not secret:
        keep(users, mine)
    report = {}
    try:
        (copy if a.does == "copy" else paste)(a.ae, out, desk, report)
    finally:
        desk.since = None
        # (Somebody who stopped this may have copied something since.)
        if program(U.GetClipboardOwner()).lower() in ("", "afterfx.exe", os.path.basename(sys.executable).lower()):
            desk.put(mine)
        shutil.rmtree(users, ignore_errors=True)
        print("the user's clipboard is back:", [name for name, _ in mine])
        (out / f"report-{a.does}.json").write_text(json.dumps(report, indent=1, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
