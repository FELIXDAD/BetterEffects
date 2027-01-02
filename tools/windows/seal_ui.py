"""Real desktop input and independent project/UI readback for seal_014.py."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

from PIL import Image, ImageGrab

MAC = sys.platform == "darwin"
if MAC:
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "mac"))
    import docked_panel as apple
else:
    from bae_window import Bae, U, write
    from plugin_market import Market
    from press_keys import press


def check(good, actual):
    if not good:
        raise AssertionError(str(actual)[:700])


def wait(read, expected, seconds=18):
    end = time.monotonic() + seconds
    while True:
        actual = read()
        if actual:
            return actual
        if time.monotonic() >= end:
            raise TimeoutError(f"expected {expected}, got {actual!r}")
        time.sleep(.28)


def mid(rect):
    l, t, r, b = rect
    return (l + r) // 2, (t + b) // 2


class Mac:
    """The same endpoint protocol as bae_window.Bae, plus macOS system events."""
    def __init__(self, exe, folder, home, log="info", project=None):
        self.home = home
        self.log = (folder / "bae.txt").open("ab")
        self.session = None
        self.n = 0
        args = [exe, "--log", log] + ([project] if project else [])
        self.process = subprocess.Popen(args, stdout=self.log, stderr=self.log,
                                        env={**os.environ, "BAE_HOME": str(home)})
        apple.ours.pid = self.process.pid

    def endpoint(self):
        for file in self.home.rglob("mcp-endpoint.json"):
            try:
                data = json.loads(file.read_text())
            except (FileNotFoundError, json.JSONDecodeError):
                # Startup can publish the path before the first write finishes.
                continue
            if data["pid"] == self.process.pid:
                return data

    def ask(self, method, params):
        self.n += 1
        data = wait(self.endpoint, "MCP endpoint")
        body = {"jsonrpc": "2.0", "method": method, "params": params}
        if not method.startswith("notifications/"):
            body["id"] = self.n
        headers = {"Authorization": "Bearer " + data["token"], "Content-Type": "application/json",
                   "Accept": "application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        # Only the desktop application's own loopback endpoint. No Python proxy discovery.
        assert re.fullmatch(r"http://127\.0\.0\.1:\d+/mcp", data["url"])
        fields="".join(k+": "+v+"\n" for k,v in headers.items()).encode()
        proc=subprocess.run(["/usr/bin/curl","-q","--noproxy","*","--silent","--show-error","--fail",
              "--max-time","30","--dump-header","-","--header","@-","--data-binary",json.dumps(body),data["url"]],
              input=fields,stdout=subprocess.PIPE,timeout=32,check=True)
        head,sep,raw=proc.stdout.partition(b"\r\n\r\n")
        assert sep
        for line in head.decode("latin1").splitlines():
            if line.lower().startswith("mcp-session-id:"):
                self.session=line.split(":",1)[1].strip()
        return json.loads(raw) if raw.strip() else {}

    def tool(self, name, **args):
        if not self.session:
            self.ask("initialize", {"protocolVersion": "2025-03-26", "capabilities": {},
                                    "clientInfo": {"name": "seal", "version": "1"}})
            self.ask("notifications/initialized", {})
        result = self.ask("tools/call", {"name": name, "arguments": args})
        return "".join(c.get("text", "") for c in result["result"]["content"])

    def rows(self):
        data = subprocess.check_output([os.environ["SEAL_AX"], "rows", str(self.process.pid)], timeout=25)
        return json.loads(data)

    def type_path(self, text):
        # Use System Events as in the Mac updater walk. The native file
        # panel can discard Unicode chunks posted as virtual key code 0.
        apple.ours()
        subprocess.run(["osascript", "-e", """on run argv
tell application "System Events"
    if unix id of (first process whose frontmost is true) is not (item 1 of argv as integer) then error "focus lost"
    keystroke (item 2 of argv)
end tell
end run""", str(self.process.pid), str(text)], check=True, timeout=15)
        time.sleep(1.5)


class Desktop:
    def __init__(self, exe, out):
        self.exe, self.out = exe, out
        self.zh = os.getenv("SEAL_LANG") == "zh"
        self.prefix = "zh-" if self.zh else ""
        self.home = out / (self.prefix + "profile")
        (self.home / "config").mkdir(parents=True)
        self.app, self.started = None, False
        os.environ.update(BAE_LANG="zh" if self.zh else "en", BAE_HOME=str(self.home))

    def open(self, exe=None, theme="darkest", project=None):
        exe = exe or self.exe
        settings = self.home / "config/preferences.json"
        if not settings.exists():
            values = {"appearance.language": "zh-CN" if self.zh else "en", "appearance.color_theme": theme,
                      "updates.check_automatically": False, "updates.install_automatically": False,
                      "startup_repair.enable_home_screen": False, "previews.cache_frames_when_idle": False}
            settings.write_text(json.dumps({"kind": "bae-preferences", "version": 1, "data": values}))
        print("Opening", exe.name, theme, flush=True)
        if MAC:
            self.app = Mac(exe, self.out, self.home, project=project)
        else:
            self.app = Bae(str(exe), str(self.out), home=str(self.home), project=project)
        wait(self.app.endpoint, "desktop agent", 65)
        if MAC:
            apple.osa(f"""tell application "System Events" to tell (first process whose unix id is {self.app.process.pid})
set frontmost to true
repeat 60 times
if (count of windows) > 0 then exit repeat
delay 0.3
end repeat
set position of window 1 to {{0, 30}}
set size of window 1 to {{1440, 870}}
end tell""", "AppleScript")
            time.sleep(5)
            apple.ours()
            self.app.rows()  # Activate AccessKit before the first scene is drawn.
        else:
            self.app.prepared(65)
            self.app.front()
            self.d = Market(self.app, str(self.out / "picture.png"))
        time.sleep(1)

    def stop(self, graceful=False):
        if not self.app:
            return
        if getattr(self.app, "restarted", False):
            # The updater launched this instance. Never close another process by PID.
            try:
                self.app.tool("script_run", source="app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1")
            except (OSError, KeyError):
                pass
            finally:
                self.app.log.close()
                self.app = None
            return
        proc = self.app.process
        try:
            if graceful:
                try:
                    self.app.tool("script_run", source="app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES);app.quit();1")
                except (OSError, KeyError):
                    pass
                proc.wait(25)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(10)
            self.app.log.close()
            self.app = None

    def reattach(self, binary):
        """Locate the newly launched instance by its private profile and exact executable."""
        from types import SimpleNamespace
        previous = self.app.process
        previous.wait(60)

        def restarted():
            for path in self.home.rglob("mcp-endpoint.json"):
                try:
                    pid = int(json.loads(path.read_text(encoding="utf-8"))["pid"])
                except (OSError, ValueError, KeyError):
                    continue
                if pid == previous.pid:
                    continue
                if MAC:
                    current = apple.osa('ObjC.import("AppKit"); ObjC.unwrap($.NSRunningApplication.'
                                        f'runningApplicationWithProcessIdentifier({pid}).executableURL.path)')
                    if current and Path(current).resolve() == binary.resolve():
                        apple.ours.pid = pid
                        return pid
                else:
                    from update_itself import Running
                    self.app.exe = os.path.normcase(str(binary))
                    window = Running.found(self.app, previous.pid)
                    if window and self.app.pid == pid:
                        self.app.window = window
                        return pid

        pid = wait(restarted, "new BAE process from the updated installation", 110)
        self.app.process, self.app.session = SimpleNamespace(pid=pid), None
        self.app.restarted = True
        if not MAC:
            self.app.front()
            self.d = Market(self.app, str(self.out / "picture.png"))
        print("Restart", previous.pid, "→", pid, flush=True)

    def shot(self, name):
        # UI Automation can see a control one frame before WARP presents it.
        # Avoid a synchronous agent request inside a native popup or a drag.
        urgent = name in ("editing", "drag", "render")
        desk = getattr(self, "d", None)
        if not MAC and desk and self.app and not urgent and not desk.menus() and not self.app.dialog():
            try:
                desk.settle(seconds=2)
            except (OSError, KeyError) as error:
                print("Frame settling", error, flush=True)
        time.sleep(.45 if MAC or urgent else .95)
        dest = self.out / (self.prefix + name + ".png")
        if MAC:
            subprocess.run(["screencapture", "-x", str(dest)], timeout=15, check=True)
        else:
            ImageGrab.grab().save(dest)
        check(dest.stat().st_size > 1000, f"empty screen {dest.name}")
        print("Saved", dest.name, flush=True)

    def before(self):
        self.shot("before")
        self.started = True

    def js(self, source):
        data = self.app.tool("script_run", source=source)
        reply = json.loads(data)
        check("result" in reply.get("output", {}) and not reply["output"].get("error"),
              f"script {source[:80]} gave {data[:480]}")
        return reply["output"]["result"]

    def scene(self, extra="", name="Seal"):
        self.open()
        result = self.js(f'var c=app.project.items.addComp("{name}",640,360,1,2,25);'
                         'var l=c.layers.addSolid([1,0,0],"Red",100,80,1);c.openInViewer();'
                         + extra + '"ready";')
        check(result == "ready", result)
        time.sleep(1)

    def rows(self):
        return self.app.rows() if MAC else self.d.panels.read()

    def find(self, pattern):
        return [r for label, *r in self.rows() if re.search(pattern, label) and r[2] > r[0] and r[3] > r[1]]

    def box(self, pattern, index=0, seconds=14):
        try:
            return wait(lambda: self.find(pattern), pattern, seconds)[index]
        except TimeoutError:
            print("Visible controls", [n[0] for n in self.rows()][-90:], flush=True)
            raise

    def click(self, point, right=False):
        if MAC:
            apple.click(*point, right=right)
            time.sleep(.55)
        else:
            self.d.hand.click(point, button="right" if right else "left")
        time.sleep(.5)

    def tap(self, pattern, index=0):
        print("Click", pattern, flush=True)
        self.click(mid(self.box(pattern, index)))

    def finder_drag(self, file, target):
        # The isolated Finder window is on the right, clear of the project panel.
        subprocess.run(["open", "-R", file], check=True)
        time.sleep(2)
        app = 'Application("System Events").processes.byName("Finder")'
        code = f"""
        const finder = {app};
        if (!finder.frontmost()) throw Error("Finder not frontmost");
        const win = finder.windows[0];
        if (win.name() !== "drop") throw Error("wrong folder");
        win.position = [570, 60]; win.size = [580, 400]; delay(.5);
        let point = null;
        for (const el of win.entireContents()) {{
          try {{
            if (!/^(Stagger|Mountain)(\\.(baeplugin|svg))?$/.test(el.name() || el.value())) continue;
            const [x,y] = el.position(), [w,h] = el.size();
            if (w>1 && h>1) {{point = [x+12, y+h/2]; break;}}
          }} catch (_) {{}}
        }}
        JSON.stringify(point)
        """
        start = wait(lambda: json.loads(apple.osa(code) or "null"), "Finder selection")
        self.before()
        x, y = start
        a, b = target
        try:
            apple.osa(apple.EVENTS + f"""
                if (!{app}.frontmost()) throw Error("Finder lost focus");
                mouse(5,{x},{y});mouse(1,{x},{y});delay(.35);
                for(let i=1;i<=26;i++) mouse(6,{x}+({a-x})*i/26,{y}+({b-y})*i/26);
            """)
            self.shot("drag")
        finally:
            apple.osa(apple.EVENTS + f"mouse(2,{a},{b});")
        apple.osa(f'if ({app}.windows[0].name()==="drop") {app}.windows[0].buttons.byName("close button").click()')
        apple.osa(f'tell application "System Events" to set frontmost of (first process whose unix id is {self.app.process.pid}) to true', "AppleScript")

    def open_tile(self, point):
        x, y = point
        apple.ours()
        apple.osa(apple.EVENTS + f"""
        mouse(5, {x}, {y});
        for (let count of [1,2]) for (let kind of [1,2]) {{
          const e = $.CGEventCreateMouseEvent(null, kind, {{x: {x}, y: {y}}}, 0);
          $.CGEventSetIntegerValueField(e, 1, count);
          $.CGEventPost(0, e); delay(0.055);
        }}
        """)

    def drag(self, start, end):
        if MAC:
            apple.ours()
            x, y = start
            a, b = end
            apple.osa(apple.EVENTS + f"mouse(5,{x},{y});mouse(1,{x},{y});"
                      f"for(let i=1;i<=16;i++)mouse(6,{x}+({a-x})*i/16,{y}+({b-y})*i/16);mouse(2,{a},{b});")
        else:
            self.d.hand.drag(start, end)
        time.sleep(.7)

    def key(self, chord):
        if MAC:
            apple.ours()
            codes = {"N": 45, "Tab": 48, "C": 8, "Space": 49, "Esc": 53, "Enter": 36, "Delete": 117, "Backspace": 51, "M": 46, "O": 31, "I": 34,
                     "S": 1, "Z": 6, "D": 2, "F4": 118, "A": 0, "V": 9, "G": 5, "U": 32, "Y": 16, "Backtick": 50, "Right": 124, "W": 13}
            mods = (0x100000 if "Ctrl+" in chord else 0) | (0x20000 if "Shift+" in chord else 0)
            apple.osa(apple.EVENTS + f'key({codes[chord.split("+")[-1]]},{mods});')
        else:
            press(chord)
        time.sleep(.35)

    def menu(self, *path):
        print("Menu", path, flush=True)
        if MAC:
            apple.menu(*path)
            time.sleep(.8)
        elif self.zh:
            # Win32 exposes e.g. 编辑(E) in the menu bar and 清除\\tDel in the popup.
            head, choice = path
            title = r"^" + re.escape(head) + r"(?:\([A-Za-z]\))?$"
            item = re.compile(r"^" + re.escape(choice) + r"(?:\([A-Za-z]\))?(?:\t.*)?$")
            self.d.hand.click(self.d.middle(title, (0, 20, 700, 50)))
            def find_choice():
                return [rect for menu in self.d.menus() for name, *rect in self.d.inside(menu)
                        if item.fullmatch(name) and rect[2] > rect[0]]
            self.click(mid(wait(find_choice, choice)[-1]))
        else:
            self.d.menu(*path)
        time.sleep(.55)

    def choose(self, path):
        if MAC:
            time.sleep(3)
            saving = not path.exists()
            self.key("Ctrl+Shift+G")
            time.sleep(2)
            self.app.type_path(path.parent if saving else path)
            self.shot("picker-" + path.stem)
            self.key("Enter")
            time.sleep(2)
            if saving:
                self.key("Ctrl+A")
                self.app.type_path(path.name)
            self.shot("chosen-" + path.stem)
            self.key("Enter")
            time.sleep(2)
        else:
            wait(self.app.dialog, "system picker", 22)
            time.sleep(.9)
            self.key("Ctrl+A")
            write(str(path))
            time.sleep(.5)
            self.key("Enter")
            wait(lambda: not self.app.dialog(), "picker closes", 30)
        time.sleep(1)

    def read_project(self, path):
        self.key("Ctrl+O")
        self.choose(path)
        wait(lambda: self.js("app.project.numItems;") > 0, "opened project", 40)
