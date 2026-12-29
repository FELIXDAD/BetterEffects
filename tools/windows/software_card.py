"""Without a graphics card BAE offers Microsoft's current software one, fetches it and draws with it (Windows).

    python tools/windows/software_card.py path/to/bae.exe out_folder

For a computer without a graphics card whose Windows has an old software one, as GitHub's have. The first start
asks, and takes a "no"; the next ones say what that means, with a way to it. Without the internet the window
says so and stays; with it the file comes, Windows trusts who signed it, and after BAE's restart it is drawn
with. Needs an administrator, who takes the internet away for a moment. About five minutes. See bae_window.py:
only for a computer nobody uses.
"""

import glob
import json
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from auto_save import Session  # noqa: E402
from bae_window import ENTER, Results, press, until  # noqa: E402

WHY = "part of Windows that draws|画图组件太旧"
LEFT = "No graphics card: some effects|没有显卡：有些效果"
DOWNLOAD = r"Download \(16 MB\)|下载（16 MB）"
HOSTS = os.path.join(os.environ["SystemRoot"], "System32", "drivers", "etc", "hosts")
FILE = os.path.join("Software Card", "1.0.23", "d3d10warp.dll")


class Start(Session):
    def says(self, text, seconds=20):
        """The first thing in the window that has `text` in it."""
        return until(lambda: next((n[0] for n in self.panels.read() if re.search(text, n[0])), None), seconds, None)

    def log(self):
        with open(self.bae.log.name, encoding="utf-8", errors="replace") as log:
            return re.sub(r"\x1b\[[0-9;]*m", "", log.read())


def fetched(home):
    return [os.path.join(folder, FILE) for folder, _, _ in os.walk(home) if os.path.isfile(os.path.join(folder, FILE))]


def running(home, before):
    """The process of the BAE that works in `home`, once it is another one than `before`."""
    for file in glob.glob(os.path.join(home, "**", "mcp-endpoint.json"), recursive=True):
        with open(file, encoding="utf-8") as there:
            pid = json.load(there)["pid"]
        if pid != before:
            return pid
    return None


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    exe, out, r = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), Results()
    os.environ["BAE_FIRST_START"] = "1"
    first = Start(exe, out)
    if "Microsoft Basic Render Driver" not in first.log():
        first.kill()
        return r.skipped("this computer has a graphics card")
    # (Before it the first start asks how fast or how fine BAE is to be.)
    if not first.says(WHY, 5):
        first.bae.shot("before")
        press(ENTER)
    asked = first.says(WHY)
    first.bae.shot("asked")
    r.add(bool(asked), f"the first start asks: {asked!r}")
    r.add(first.button("Not Now|以后再说"), "it takes a no")
    time.sleep(2)
    r.add(not first.says(WHY, 1), "and is gone")
    r.add(not fetched(Session.home), "nothing was fetched")
    first.kill()

    second = Start(exe, out)
    left = second.says(LEFT)
    second.bae.shot("left")
    r.add(bool(left), f"the next start says what that means: {left!r}")
    r.add(not second.says(WHY, 1), "and does not ask again")
    r.add(second.button(r"Download\.\.\.|下载\.\.\."), "there is a way to it")
    r.add(bool(second.says(WHY)), "which opens the window")
    with open(HOSTS, encoding="ascii") as file:
        before = file.read()
    try:
        with open(HOSTS, "a", encoding="ascii") as file:
            file.write("\n127.0.0.1 api.nuget.org\n")
        os.system("ipconfig /flushdns >nul")
        r.add(second.button(DOWNLOAD), "without the internet: Download")
        failed = second.says("That did not work|没有成功", 90)
        second.bae.shot("no_internet")
        r.add(bool(failed), f"says that it did not work: {failed!r}")
        r.add(not fetched(Session.home), "and nothing half is left where it is looked for")
    finally:
        with open(HOSTS, "w", encoding="ascii") as file:
            file.write(before)
        os.system("ipconfig /flushdns >nul")
    r.add(second.button(DOWNLOAD), "with it: Download again")
    time.sleep(0.7)
    second.bae.shot("downloading")
    done = second.says("BAE uses it after a restart|重开 BAE 以后就用它", 180)
    second.bae.shot("done")
    r.add(bool(done), f"it is there: {done!r}")
    r.add(len(fetched(Session.home)) == 1, f"in BAE's own folder: {fetched(Session.home)}")
    r.add(second.button("Restart BAE|重新启动 BAE"), "BAE is started again")
    r.add(until(lambda: second.bae.process.poll() is not None, 40, None) is not None, "the old one ends")
    used = until(lambda: re.search("Microsoft's software card .*", second.log()), 60, None)
    r.add(bool(used), f"the new one draws with it: {used and used[0]}")
    again = until(lambda: running(Session.home, second.bae.process.pid), 60, None)
    time.sleep(3)
    if again:
        os.kill(again, 9)

    third = Start(exe, out)
    r.add("Microsoft's software card" in third.log(), "and so does every one after it")
    r.add(not third.says(f"{WHY}|{LEFT}", 8), "which says nothing any more")
    third.bae.shot("after")
    third.kill()
    print("RESULT failed:", r.failed, flush=True)
    sys.exit(1 if r.failed else 0)


if __name__ == "__main__":
    main()
