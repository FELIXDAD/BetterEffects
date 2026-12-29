"""BAE brings itself up to date, in the real window (Windows).

    python tools/windows/update_itself.py old_folder new.zip broken.zip out_folder project

`old_folder` is an unpacked BAE that was compiled with BAE_UPDATE_RELEASES=http://127.0.0.1:8123/releases
and BAE_UPDATE_KEY, the packages are signed with that key (`cargo xtask sign`), and broken.zip has a
bae.exe that says its version and otherwise ends at once. The releases page is this program.

The new version is downloaded while the project is open: where new.zip has a small package beside it
for this old one, only that. The box comes up when it is ready, BAE restarts as the new version with
the same project, what the user put into its folder is still there. Then there is the broken version:
the one before is back, with its window, and says why. Prints how long each step took. Takes the
keyboard and the pointer: only for a computer nobody uses. See bae_window.py.
"""

import ctypes as C
import json
import os
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bae_window import U, W, Bae, Results, click, open_project, press, until  # noqa: E402
from press_keys import Panels  # noqa: E402
import market_kept as K  # noqa: E402
from releases_page import Page, downloaded, publish, serve  # noqa: E402


def version_of(exe):
    said = subprocess.run([exe, "--version"], capture_output=True, text=True, timeout=120).stdout
    return (re.search(r"\d+\.\d+\.\d+", said) or [said])[0]


def program_of(window):
    """The file of the program `window` is of, and its process."""
    pid = W.DWORD()
    U.GetWindowThreadProcessId(window, C.byref(pid))
    kernel = C.WinDLL("kernel32")
    kernel.OpenProcess.restype = C.c_void_p
    handle = kernel.OpenProcess(0x1000, False, pid.value)
    name, length = C.create_unicode_buffer(1024), W.DWORD(1024)
    kernel.QueryFullProcessImageNameW(C.c_void_p(handle), 0, name, C.byref(length))
    kernel.CloseHandle(C.c_void_p(handle))
    return name.value, pid.value


def moment(there, seconds):
    """When `there` was so first, to a fiftieth of a second."""
    end = time.time() + seconds
    while time.time() < end and not there():
        time.sleep(0.02)
    return time.time()


def why(bae, box):
    """BAE was asked to end and is still there: what is to see, and what each of its threads does."""
    pid = program_of(bae.window)[1] if U.IsWindow(bae.window) else bae.process.pid
    results = [name for name, *_ in box.panels.read()] if U.IsWindowVisible(bae.window) else "its window is gone"
    print("RESULT BAD the old BAE does not end:", results, flush=True)
    bae.shot("does_not_end")
    look = r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
    if os.path.isfile(look):
        with open(os.path.join(bae.out, "threads.txt"), "wb") as file:
            subprocess.run([look, "-p", str(pid), "-pv", "-c", "~*kn 50; q"], stdout=file, timeout=240)


def title_of(window):
    text = C.create_unicode_buffer(512)
    U.GetWindowTextW(window, text, 512)
    return text.value


class Running(Bae):
    """A BAE that somebody else started: the window of `exe` that is there now."""

    def __init__(self, exe, old, before):
        self.__dict__.update(old.__dict__)
        self.session, self.exe = None, os.path.normcase(exe)
        self.window = until(lambda: self.found(before), 240, "window of the BAE that starts by itself")

    def found(self, before):
        windows = []

        def each(window, _):
            r = W.RECT()
            U.GetWindowRect(window, C.byref(r))
            if U.IsWindowVisible(window) and r.right - r.left > 500:
                program, pid = program_of(window)
                if os.path.normcase(program) == self.exe and pid != before:
                    windows.append((window, pid))
            return True

        U.EnumWindows(C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)(each), 0)
        if windows:
            self.pid = windows[0][1]
            return windows[0][0]
        return None


SAVE = """var c = null; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "Eyes 2") c = app.project.item(i);
c.openInViewer(); c.time = 10 / 24; app.project.save(new File(%s)); "saved";"""
VIEW = """var c = app.project.activeItem; "VIEW=" + (c ? c.name + " at " + c.time.toFixed(4) : "none") + " of " + (app.project.file ? app.project.file.name : "no file") + "=";"""


def start(exe, out, home):
    """bae_window's, with settings that are there already."""
    bae = Bae(exe, out, home=home)
    until(bae.endpoint, 60, "endpoint")
    time.sleep(6)
    bae.front()
    bae.shot("start")
    return bae


def asks(bae):
    """`call` of market_kept.py."""
    def call(tool, arguments):
        if not bae.session:
            bae.tool("selection_get")
        return bae.ask("tools/call", {"name": tool, "arguments": arguments})["result"]

    return call


def market(bae, results, when):
    """The market says of both that they are installed, in its window."""
    try:
        from plugin_market import Market
    except (ImportError, OSError) as e:
        return print("the market's window is not looked at here:", e, flush=True)
    try:
        d = Market(bae, os.path.join(bae.out, "picture.png"))
        d.open_market()
        d.push("^Installed$")
        # (What comes with BAE since 0.2.8 has a switch and no Remove; the list is longer than the window.)
        until(lambda: d.names("^Enabled "), 30, None)
        bae.shot(f"market {when}")
        listed, twice = {}, set()
        for _ in range(9):
            there = [name for name, *_ in d.panels.read()]
            now = [name for name in there if name.startswith("Enabled ")]
            twice |= {name for name in now if now.count(name) > 1}
            for name in now:
                listed[name] = f"Remove... {name[8:]}" in there
            d.hand.wheel(d.cards(), -3)
            d.settle()
        bae.shot(f"market {when}, lower end")
        print(f"{when}: in the list of the market, and whether each can be removed: {listed}", flush=True)
        results.add(all(f"Enabled {name}" in listed for name in K.NAMES), f"{when}: the market says that they are installed: {len(listed)} in all")
        results.add(not twice, f"{when}: nothing is in the list twice: {sorted(twice) or 'nothing'}")
        d.close_market()
    except AssertionError as e:
        bae.shot(f"no market {when}")
        for _ in range(3):
            press(0x1B)
            time.sleep(0.3)
        results.add(False, f"{when}: the market: {e}")


class Id:
    """As much of a process as asking BAE needs."""

    def __init__(self, pid):
        self.pid = pid


def view_of(bae):
    """The comp in front and its time."""
    if not bae.endpoint():
        return None
    try:
        found = re.search("VIEW=([^=]*)=", bae.tool("script_run", source=VIEW))
    except (OSError, ValueError, KeyError) as e:
        bae.session = None
        return f"no answer: {e!r}"
    return found[1] if found else None


def place_of(bae):
    r = W.RECT()
    U.GetWindowRect(bae.window, C.byref(r))
    return [r.left, r.top, r.right, r.bottom], "maximized" if U.IsZoomed(bae.window) else "not maximized"


class Box:
    """The box at the lower right, as a screen reader hears it."""

    def __init__(self, bae):
        self.panels, self.pid = Panels(bae.window), program_of(bae.window)[1]

    def has(self, *texts):
        """Where the first of `texts` is that the window shows."""
        for name, *place in self.panels.read():
            if any(text in name for text in texts):
                return name, place
        return None

    def press(self, text, last=True):
        """Clicks the button that says `text`: the lowest one, which is the box's, or else the first."""

        def there():
            places = [place for name, *place in self.panels.read() if name == text and place[2] > place[0]]
            return sorted(places, key=lambda place: place[1])[-1 if last else 0] if places else None

        # (Where it is once nothing moves any more, as somebody clicks who has seen it.)
        found = until(there, 60, f"button “{text}”") and there()
        if found:
            left, top, right, bottom = found
            click((left + right) // 2, (top + bottom) // 2)
        return found

    def menu(self, name, item):
        """Chooses `item` in the menu `name` of the menu bar."""
        self.press(name, last=False)

        def there():
            window = None
            while window := U.FindWindowExW(None, window, "#32768", None):
                if U.IsWindowVisible(window) and program_of(window)[1] == self.pid:
                    return next((place for name, *place in Panels(window).read() if name.startswith(item)), None)
            return None

        found = until(there, 30, f"“{item}” in the menu {name}")
        if found:
            left, top, right, bottom = found
            click((left + right) // 2, (top + bottom) // 2)
        return found


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    old, new, broken, out, project = map(os.path.abspath, sys.argv[1:6])
    results = Results()
    folder = os.path.join(out, "BAE 程序")
    shutil.copytree(old, folder)
    # What the user puts there: plug-ins, scripts, panels, and one file beside the program.
    mine = ["Plug-ins/Mine/mine.txt", "Scripts/mine.jsx", "Scripts/ScriptUI Panels/mine panel.jsx", "my notes.txt"]
    mine = {os.path.join(folder, *name.split("/")): f"// {name}\n" for name in mine}
    for name, text in mine.items():
        os.makedirs(os.path.dirname(name), exist_ok=True)
        with open(name, "w") as file:
            file.write(text)

    # A file of the installation that is not as it was: the small package does not make the new version of it, so the whole one comes.
    if os.environ.get("CHANGED"):
        # (One that is the same in both versions: of one that is patched, a line more at its end is not looked at.)
        text = os.path.join(folder, "ThirdPartyNotices", "FFmpeg.txt")
        with open(text, "a") as file:
            file.write("\nchanged by hand\n")
        print("changed in the installation:", os.path.relpath(text, folder), flush=True)

    def all_mine():
        return all(os.path.isfile(name) and open(name).read() == text for name, text in mine.items())

    exe = os.path.join(folder, "bae.exe")
    first = version_of(exe)
    serve()
    second = publish(new)
    print("from", first, "to", second, flush=True)

    home = os.path.join(out, "home")
    os.makedirs(os.path.join(home, "config"))
    env = {**os.environ, "BAE_HOME": home}
    print("from the market:", K.install(exe, env), flush=True)
    bae = start(exe, out, home)
    results.add(open_project(bae, project) is not False, "a project is open")
    box, heard = Box(bae), []

    def ready():
        found = box.has(f"BAE {second}")
        heard.extend([found[0]] if found else [])
        return found and box.has("Restart and Update")

    results.add(until(ready, 240, None), "the box says by itself that the new version is ready")
    results.add({name for name in heard if "is ready" not in name} == set(), f"and nothing before: {set(heard)}")
    small = [name for name in Page.packages if f"-from-{first}-" in name and name.endswith(".zip")]
    wanted = small + [os.path.basename(new)] if small and os.environ.get("CHANGED") else small or [os.path.basename(new)]
    results.add(downloaded() == wanted, f"downloaded: {downloaded()}")
    time.sleep(2)
    bae.shot("ready")
    results.add(version_of(exe) == first, "until then nothing is changed")
    # Another comp than the first in front, at another time than the start, and that saved.
    project = os.path.join(out, "view.bae")
    # (The market's window is looked at afterwards only: until 0.2.7 its place in the menu was below the screen.)
    print(bae.tool("script_run", source=K.USE)[:300], flush=True)
    print(bae.tool("script_run", source=SAVE % json.dumps(project))[:300], flush=True)
    until(lambda: "view.bae" in (view_of(bae) or ""), 30, "saved project")
    view, place, values = view_of(bae), place_of(bae), K.values(asks(bae))
    print("the effect:", values, flush=True)
    frame = K.picture(asks(bae), os.path.join(out, "frame before.png"))
    print("before:", view, place, flush=True)
    bae.shot("before")
    before = bae.process.pid
    box.press("Restart and Update")
    clicked = time.time()
    ended = moment(lambda: bae.process.poll() is not None, 60) - clicked
    if bae.process.poll() is None:
        why(bae, box)
    bae.exe = os.path.normcase(exe)
    window = moment(lambda: Running.found(bae, before), 240) - clicked
    print(f"TIME after the click: the old BAE ended {ended:.1f} s, the new window {window:.1f} s", flush=True)
    bae = Running(exe, bae, before)
    results.add(bae.window is not None, "BAE is there again")
    bae.process = Id(bae.pid)
    moment(lambda: view_of(bae) == view, 60)
    print(f"TIME the project with its comp is there {time.time() - clicked:.1f} s after the click", flush=True)
    results.add(view_of(bae) == view and "Eyes 2" in view, f"the comp and its time are as before: {view}, now {view_of(bae)}")
    time.sleep(3)
    after = until(lambda: K.values(asks(bae)) == values, 20, None) and values or K.values(asks(bae))
    results.add(values and after == values, f"the effect from the market is on the layer, with what was set: {after}")
    same = K.differ(frame, K.picture(asks(bae), os.path.join(out, "frame after.png")))
    results.add(same == (0, 0), f"the frame is the same to the pixel (how many are not, by how much): {same}")
    there = K.listed(exe, env)
    results.add(len(there) == 2 and all(p.endswith("loaded") for p in there), f"both are installed: {there}")
    results.add(place_of(bae) == place, f"the window is where it was: {place}, now {place_of(bae)}")
    results.add(U.GetForegroundWindow() == bae.window, "in front of everything, by itself")
    bae.front()
    results.add(version_of(exe) == second, f"it is {second}")
    box = Box(bae)
    results.add(until(lambda: box.has(f"updated to {second}"), 120, None), "it says that it was updated")
    bae.shot("updated")
    results.add(until(lambda: os.path.basename(project) in title_of(bae.window), 60, None), "the project is open again")
    results.add(all_mine(), "the user's plug-ins, scripts, panels and other files in the folder are there")
    # (This project says too that a font is missing.)
    if box.has("Resolve Fonts"):
        box.press("OK", last=False)
        until(lambda: not box.has("Resolve Fonts"), 20, "end of the question about fonts")
    box.press("OK")
    market(bae, results, "after")
    K.once(exe, env, folder, results)
    was, now, said = K.use_script(asks(bae))
    results.add(was and now and now != was, f"the script from the market works: {was} to {now} {'' if now != was else said}")
    bae.tool("script_run", source="app.project.save(); 1;")
    bae.shot("the script moved the layers")

    if sys.argv[3] == "-":
        # (The release's own package: it looks at GitHub from now on.)
        subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True)
        print("RESULT failed:", results.failed, flush=True)
        sys.exit(1 if results.failed else 0)
    third = publish(broken)
    results.add(box.menu("Help", "Check for Updates"), "Help has “Check for Updates…”")
    results.add(until(lambda: box.has(f"BAE {third}"), 60, None), "asked for it finds the next version")
    before = bae.pid
    box.press("Restart and Update")
    moment(lambda: not U.IsWindow(bae.window), 60)
    if U.IsWindow(bae.window):
        why(bae, box)
    bae = Running(exe, bae, before)
    results.add(bae.window is not None, "after a version that ends at once BAE is there again")
    bae.front()
    results.add(version_of(exe) == second, f"it is {second} still")
    results.add(all_mine(), "the user's files are there still")
    box = Box(bae)
    results.add(until(lambda: box.has(f"{third} did not start"), 120, None), "it says so")
    bae.shot("went_back")
    asked = {agent for _, head in Page.asked for name, agent in head.items() if name.lower() == "user-agent"}
    results.add(asked == {"BAE-update"}, f"nothing of the user is asked along: {asked}")
    logs = os.path.join(bae.home, "logs", "update.log")
    if os.path.isfile(logs):
        shutil.copy(logs, os.path.join(out, "update.log"))
        with open(logs, encoding="utf-8") as file:
            said = file.read()
        print(said)
        results.add(f"{second} becomes {third}" in said and f"back to {second}" in said, "BAE's log says what was done")
    subprocess.run(["taskkill", "/F", "/IM", "bae.exe"], capture_output=True)
    print("RESULT failed:", results.failed, flush=True)
    sys.exit(1 if results.failed else 0)


if __name__ == "__main__":
    main()
