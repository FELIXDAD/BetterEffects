"""tools/windows/update_itself.py on a computer that somebody uses (the 5090): the same steps on a desktop nobody sees.

    python update_unseen.py [--seen] old_folder new.zip broken.zip out_folder project

No key, no pointer, no picture of the screen: buttons are pressed as a screen reader presses them, the project is
given to BAE when it starts. Only programs in out_folder are ended. BAE's settings are in out_folder, too.
--seen: on the user's own desktop, for where the other one does not do."""

import ctypes as C
import os
import subprocess
import sys
import time
from ctypes import wintypes as W

DESK = "bae-update"


def outside(args, seconds=1500):
    """Runs this file on the other desktop, and says what it said."""
    U, K = C.WinDLL("user32", use_last_error=True), C.WinDLL("kernel32", use_last_error=True)

    class Start(C.Structure):
        _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR),
                    *[(n, W.DWORD) for n in ("x", "y", "w", "h", "cx", "cy", "fill", "flags")],
                    ("show", W.WORD), ("cb2", W.WORD), ("r2", C.c_void_p), ("i", W.HANDLE), ("o", W.HANDLE), ("e", W.HANDLE)]

    class Made(C.Structure):
        _fields_ = [("p", W.HANDLE), ("t", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]

    U.CreateDesktopW.restype = W.HANDLE
    U.CreateDesktopW.argtypes = [W.LPCWSTR, C.c_void_p, C.c_void_p, W.DWORD, W.DWORD, C.c_void_p]
    desk = U.CreateDesktopW(DESK, None, None, 0, 0x10000000, None)
    assert desk, C.get_last_error()
    said = args[3] + ".txt"
    line = subprocess.list2cmdline([sys.executable, "-X", "utf8", os.path.abspath(__file__), "--inside", said, *args])
    start, made = Start(cb=C.sizeof(Start), desktop="winsta0\\" + DESK), Made()
    assert K.CreateProcessW(None, C.create_unicode_buffer(line), None, None, False, 0x08000000, None, None,
                            C.byref(start), C.byref(made)), C.get_last_error()
    late = K.WaitForSingleObject(made.p, seconds * 1000)
    code = W.DWORD()
    K.GetExitCodeProcess(made.p, C.byref(code))
    with open(said, encoding="utf-8", errors="replace") as file:
        print(file.read())
    if late:
        print("RESULT BAD it did not end")
        K.TerminateProcess(made.p, 1)
        end_ours(args[3])
    sys.exit(1 if late else code.value)


def end_ours(folder):
    """Ends the programs that are in `folder`, no other BAE."""
    find = ("Get-Process bae* -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($env:OURS, "
            "[StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { \"ended $($_.Id) $($_.ProcessName)\"; Stop-Process $_ -Force }")
    done = REAL_RUN(["powershell", "-NoProfile", "-Command", find], capture_output=True, text=True,
                    env={**os.environ, "OURS": os.path.abspath(folder) + os.sep})
    print(done.stdout.strip(), done.stderr.strip()[-300:], flush=True)


REAL_RUN = subprocess.run


def inside(args):
    old, new, broken, out, project = map(os.path.abspath, args)
    sys.argv = ["update_itself.py", *args]
    os.environ["BAE_LANG"] = "en"
    # (curl is given the system's proxy, which need not know this computer's own page.)
    os.environ["NO_PROXY"] = "127.0.0.1"
    import bae_window as B
    import press_keys as P
    import update_itself as T

    began = time.time()

    def note(text):
        print(f"{time.time() - began:6.1f} s  {text}", flush=True)

    def elements(panels):
        """Everything with a name that can be pressed."""
        from comtypes.gen import UIAutomationClient as A

        root = panels.a.ElementFromHandle(panels.window)
        found = root.FindAll(4, panels.a.CreatePropertyCondition(30031, True))  # IsInvokePatternAvailable
        for i in range(found.Length):
            one = found.GetElement(i)
            yield one.CurrentName, one.GetCurrentPattern(10000).QueryInterface(A.IUIAutomationInvokePattern)

    def press(box, text, last=True):
        def there():
            try:
                return [how for name, how in elements(box.panels) if name == text]
            except Exception as e:  # noqa: BLE001 (what was there is gone again)
                print("elements:", repr(e)[:120], flush=True)
                return []

        found = T.until(there, 60, f"button “{text}”")
        if found:
            found[-1 if last else 0].Invoke()
            note(f"pressed “{text}”")
        return found

    def menu(box, name, item):
        press(box, name, last=False)

        def popup():
            window = None
            while window := B.U.FindWindowExW(None, window, "#32768", None):
                if B.U.IsWindowVisible(window) and T.program_of(window)[1] == box.pid:
                    return window
            return None

        window = T.until(popup, 30, f"menu {name}")
        if not window:
            print("in the window:", sorted({n for n, *_ in box.panels.read()})[:200], flush=True)
            return None
        names = [n for n, *_ in P.Panels(window).read()]
        print("menu", name, names, flush=True)
        for label, how in elements(P.Panels(window)):
            if label.startswith(item):
                how.Invoke()
                break
        if T.until(lambda: not popup(), 5, None) is None:
            # By its keys, for the menu alone: down to the item, and Enter.
            print("the menu is still open: by its keys", flush=True)
            steps = next(i for i, n in enumerate(n for n in names if n and n != name) if n.startswith(item)) + 1
            for vk in [0x28] * steps + [0x0D]:
                B.U.PostMessageW(window, 0x0100, vk, None)
                time.sleep(0.1)
        return True

    def start(exe, folder, settings=None):
        os.makedirs(folder, exist_ok=True)
        popen = subprocess.Popen
        B.subprocess.Popen = lambda command, **kw: popen([*command, project], **kw)
        try:
            bae = B.Bae(exe, folder, settings)
        finally:
            B.subprocess.Popen = popen
        note("the window is there")
        return bae

    def open_project(bae, _):
        comps = T.until(bae.comps, 120, "comp in the project")
        note(f"comps: {comps}")
        box = T.Box(bae)
        # (This project says that a font is missing.)
        for _ in range(20):
            if box.has("Resolve Fonts"):
                press(box, "OK", last=False)
                break
            time.sleep(0.5)
        return bool(comps)

    def run(command, *a, **kw):
        if command[0] == "taskkill":
            return end_ours(out)
        return REAL_RUN(command, *a, **kw)

    add = B.Results.add

    def told(results, good, text):
        note("")
        if text.startswith("in front") and not good:
            return results.skipped("in front of everything: not to be told on this desktop")
        return add(results, good, text)

    B.Bae.front = lambda bae: None
    B.Bae.shot = lambda bae, name: note(f"now: {name}")
    B.Results.add = told
    T.Box.press, T.Box.menu = press, menu
    T.start, T.open_project = start, open_project
    T.subprocess = type("Subprocess", (), {**vars(subprocess), "run": staticmethod(run)})
    try:
        T.main()
    finally:
        end_ours(out)


if __name__ == "__main__":
    args = sys.argv[1:]
    here = os.path.dirname(os.path.abspath(__file__))
    sys.path[:0] = [os.path.join(here, "lib"), here, os.path.join(here, "tools", "windows")]
    if args[0] == "--inside":
        sys.stdout = sys.stderr = open(args[1], "w", encoding="utf-8", buffering=1)
        inside(args[2:])
    elif args[0] == "--seen":
        inside(args[1:])
    else:
        outside(args)
