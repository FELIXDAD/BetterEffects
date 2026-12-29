"""The plug-in market with a connection, all that a person does with it, in BAE's real window.

    python tools/windows/market_online.py path/to/bae.exe out_folder project.aep

The list of the net comes by itself. It is searched and gone through by kinds and categories; a project
template and a script (which asks first) are installed from it, and an effect from a file, as BAE brings its own
ones along. All are used without starting BAE again: on a layer, with a parameter changed, in an exported
movie and a saved project. The effect is switched off and on, removed (the project still opens and keeps it)
and installed again, goes to a newer version from a file, and back and on; and after BAE was closed and
started again everything is there. `walk` is the same on every system: what it is given looks, clicks and
types. Takes the keyboard and the pointer: only for a computer nobody uses.
"""

import glob
import json
import os
import re
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
PLUGINS = os.path.join(HERE, "..", "..", "plugins", "market")
# An effect that is not BAE's own: one of ours under another name.
DOTS, DOTS_ID = "Printed Dots", "com.example.printed-dots"
COMP = """var c = null; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i).name == "MOUSE") c = app.project.item(i);
"""
NONE = "for (var i = 1; i <= c.numLayers; i++) c.layer(i).selected = false;\n"
EFFECT = COMP + 'var e = c.layer("Red").property("Effects").property("Printed Dots"); '


def field(text, name):
    return re.search(rf'(?m)^{name} = "(.*?)"', text)[1]


def listed():
    """What the market has, from the repository: the names of what is to be installed (the rest BAE has), and of all."""
    install, everything = set(), set()
    for file in glob.glob(os.path.join(PLUGINS, "*", "bae-plugin.toml")):
        with open(file, encoding="utf-8") as text:
            text = text.read()
        everything.add(field(text, "name"))
        if re.search(r"(?m)^\[script\]|^\[\[template\]\]", text):
            install.add(field(text, "name"))
    return install, everything


def packed(bae, out, version):
    """The package of the effect, as `version`."""
    folder = os.path.join(out, "dots " + version)
    shutil.rmtree(folder, ignore_errors=True)
    shutil.copytree(os.path.join(PLUGINS, "halftone"), folder)
    file = os.path.join(folder, "bae-plugin.toml")
    with open(file, encoding="utf-8") as text:
        text = text.read()
    text = text.replace('"org.bae.halftone"', f'"{DOTS_ID}"', 1).replace('name = "Halftone"', f'name = "{DOTS}"')
    with open(file, "w", encoding="utf-8", newline="\n") as changed:
        changed.write(re.sub(r'(?m)^version = ".*?"', f'version = "{version}"', text, count=1))
    package = os.path.join(out, f"dots-{version}.baeplugin")
    said = subprocess.run([bae, "plugin", "pack", folder, "-o", package], capture_output=True, text=True, encoding="utf-8", errors="replace")
    assert os.path.isfile(package), f"not packed: {said.stdout[-300:]} {said.stderr[-300:]}"
    return package


def until(there, seconds):
    end = time.time() + seconds
    while time.time() < end:
        found = there()
        if found:
            return found
        time.sleep(0.5)
    return None


def walk(d, exe, out, results):
    """`d`: the window (see `Windows` below for what it has to be able to do)."""
    home, add = d.home, results.add
    there = lambda plugin: glob.glob(os.path.join(home, "**", plugin, "*", "bae-plugin.toml"), recursive=True)  # noqa: E731
    version = lambda plugin: sorted({os.path.basename(os.path.dirname(f)) for f in there(plugin)})  # noqa: E731
    select = lambda *names: d.ask(COMP + NONE + "c.openInViewer(); c.time = 0.6; " + "".join(f'c.layer("{n}").selected = true; ' for n in names) + "'set'")  # noqa: E731
    effects = lambda layer: d.ask(COMP + f'var f = c.layer("{layer}").property("Effects"), s = []; for (var i = 1; i <= f.numProperties; i++) s.push(f.property(i).name); s.join()')  # noqa: E731
    saved, movie = os.path.join(out, "market.bae"), os.path.join(out, "market.mp4")
    slashes = lambda path: json.dumps(path.replace("\\", "/"))  # noqa: E731
    package, newer = packed(exe, out, "1.0.0"), packed(exe, out, "1.1.0")

    # The list of the net, by itself.
    d.open_market()
    kept = lambda: glob.glob(os.path.join(home, "**", "market", "catalog.signed"), recursive=True)  # noqa: E731
    came = until(lambda: kept() and not d.names("^GitHub cannot be reached"), 90)
    d.settle()
    d.shot("the market")
    add(bool(came), "with a connection the list of the net comes by itself")

    # Looking for something: in English and in Chinese, and by category.
    install, everything = listed()
    offered = lambda: {n[len("Install "):] for n in d.names("^Install (?!from )")}  # noqa: E731
    for words in ("newspaper", "网点"):
        d.search(words)
        d.shot("searched for " + ("newspaper" if words == "newspaper" else "dots in Chinese"))
        cards = {n for n in d.names(".") if n in everything}
        add(cards == {"Halftone"} and not offered(), f"“{words}” finds Halftone and nothing else: {sorted(cards)}")
    d.search("no such thing at all")
    add(not {n for n in d.names(".") if n in everything}, "what is not there is not found")
    d.search("")
    cards, buttons = set(), set()
    d.top()
    for _ in range(14):
        cards |= {n for n in d.names(".") if n in everything}
        buttons |= offered()
        d.down()
    add(cards == everything, f"all {len(everything)} are there" + ("" if cards == everything else f", but {sorted(everything - cards)}"))
    add(buttons == install, f"only scripts and the template are to be installed: {sorted(buttons)}")

    # Installed: a template and a script from the net, an effect from a file.
    for name, plugin in (("Lower Thirds", "org.bae.lower-thirds"), ("Stagger Layers", "org.bae.stagger")):
        d.top()
        d.push(f"^Install {name}$")
        if plugin == "org.bae.stagger":
            asked = until(lambda: d.rects("^Allow and Install$"), 30) and until(lambda: d.lit("^Allow and Install$"), 30)
            d.settle()
            d.shot("what the script could do")
            add(bool(asked) and not there(plugin), "a script says what it could do, to be seen, and is not installed before somebody agrees")
            d.push("^Allow and Install$")
        done = until(lambda: there(plugin) and not d.rects(f"^(Install|Stop) {name}$"), 60)
        add(bool(done), f"{name} is installed: {version(plugin)}")
    d.push("^Install from File")
    d.choose(package)
    add(bool(until(lambda: there(DOTS_ID), 60)), f"{DOTS} is installed from a file: {version(DOTS_ID)}")
    d.close_market()

    # On a layer, without starting BAE again.
    select("Red")
    d.settle()
    plain = until(d.red, 60) or 0
    d.menu("Effect", "Stylize", DOTS)
    drawn = until(lambda: DOTS in effects("Red") and d.red() < plain / 10, 60)
    d.settle()
    d.shot("the effect on a layer")
    add(bool(drawn), f"the effect is in the menu at once, and it draws: red {plain} to {d.red()}, {effects('Red')}")
    before = d.viewer()
    how = d.number("Dot Size", "40")
    changed = until(lambda: d.ask(EFFECT + 'e.property("Dot Size").value') in ("40", 40), 8)
    if not changed:
        print("the window did not take the number:", how, flush=True)
        d.shot("the number was not taken")
        d.ask(EFFECT + 'e.property("Dot Size").setValue(40); "set"')
    looks = until(lambda: d.differs(before, d.viewer()), 40)
    d.settle()
    d.shot("bigger dots")
    add(bool(changed and looks), f"Dot Size typed as 40 changes the picture{'' if changed else ' (NOT typed: set by a script)'}")
    select("Green")
    d.settle()
    empty = effects("Green") + d.ask(COMP + 'c.layer("Green").property("Transform").property("Position").numKeys + " " + c.layer("Green").property("Transform").property("Opacity").numKeys')
    d.preset("Rise In")
    now = effects("Green") + d.ask(COMP + 'c.layer("Green").property("Transform").property("Position").numKeys + " " + c.layer("Green").property("Transform").property("Opacity").numKeys')
    d.shot("a preset")
    add(now != empty, f"a preset is found in Effects & Presets, and a layer has it: {empty} to {now}")
    starts = COMP + 'var s = []; for (var i = 1; i <= c.numLayers; i++) s.push(c.layer(i).startTime.toFixed(2)); s.join()'
    select("Red", "Green", "Blue")
    d.settle()
    was = d.ask(starts)
    d.menu("Animation", "Script Tools", "Stagger Down by One Frame")
    moved = until(lambda: d.ask(starts) != was, 30)
    d.shot("staggered")
    add(bool(moved), f"the script is in the menu, and moves the layers: {was} to {d.ask(starts)}")

    # Exported, from the window; and saved, and rendered from the file.
    d.ask(COMP + f"var q = app.project.renderQueue; while (q.numItems) q.item(1).remove(); var r = q.items.add(c); r.timeSpanStart = 0.4; r.timeSpanDuration = 0.8; r.outputModule(1).file = new File({slashes(movie)}); 'set'")
    d.menu("Window", "Render Queue")
    d.settle()
    if not d.rects("^Render$"):
        d.menu("Window", "Render Queue")
    d.click("^Render$")
    done = until(lambda: os.path.isfile(movie) and str(d.ask("app.project.renderQueue.item(1).status == RQItemStatus.DONE")).lower() == "true", 300)
    d.settle()
    d.shot("exported")
    add(bool(done) and os.path.getsize(movie) > 3000, f"a movie is exported: {os.path.getsize(movie) if os.path.isfile(movie) else 'none'} bytes")
    d.ask(f"app.project.save(new File({slashes(saved)})); 'saved'")
    until(lambda: os.path.exists(saved), 30)
    frame = os.path.join(out, "frame.png")

    def rendered():
        """The red there is in a frame of the saved project, without a window; and what was said."""
        if os.path.exists(frame):
            os.remove(frame)
        said = subprocess.run([exe, "render", saved, "--comp", "MOUSE", "--frame", "15", "-o", frame, "--alpha", "background", "--json"], capture_output=True, text=True, encoding="utf-8", errors="replace", env={**os.environ, "BAE_HOME": home}, timeout=300)
        if not os.path.isfile(frame):
            return None, said.stdout[-300:] + said.stderr[-300:]
        from PIL import Image

        with Image.open(frame) as picture:
            return sum(1 for p in picture.convert("RGB").getdata() if p[0] > 200 and p[1] < 60 and p[2] < 60), said.returncode

    red, code = rendered()
    add(red is not None and red < 500 and code == 0, f"the saved project renders with the effect: {red} red pixels, ended with {code}")

    # A new project from the template, and the one before again.
    d.open_market()
    d.push("^Installed$")
    d.settle()
    d.shot("installed")
    d.push("^New Project from It Lower Thirds$")
    comps = lambda: str(d.ask("var o = []; for (var i = 1; i <= app.project.numItems; i++) if (app.project.item(i) instanceof CompItem) o.push(app.project.item(i).name); o.join('|')"))  # noqa: E731
    made = until(lambda: "MOUSE" not in comps() and comps(), 60)
    d.close_market()
    d.settle()
    d.shot("a new project from the template")
    add(bool(made) and all(n in made for n in ("Bar", "Panel", "Line")), f"a new project begins from the template: {made}")

    def again():
        """The saved project, opened as a person does."""
        d.open_file(saved)
        time.sleep(1)
        good = until(lambda: "MOUSE" in comps(), 60)
        time.sleep(2)
        d.dismiss()
        select("Red")
        d.settle()
        return good

    add(bool(again()) and bool(until(lambda: 0 <= d.red() < plain / 10, 60)), "the project that was saved opens again, with the effect drawn")

    # Off and on, removed, and installed again.
    for red, what in ((lambda: d.red() > plain / 2, "switched off, the layer is drawn without it"), (lambda: d.red() < plain / 10, "switched on again, it draws")):
        d.open_market()
        d.push("^Installed$")
        d.push(f"^Enabled {DOTS}$")
        # (The market is before the picture.)
        d.close_market()
        add(bool(until(red, 60)), f"{what}: red {d.red()}")
        d.shot(what.split(",")[0])
    d.open_market()
    d.push("^Installed$")
    d.push(f"^Remove\\.\\.\\. {DOTS}$")
    d.push(f"^Remove {DOTS}$")
    add(bool(until(lambda: not there(DOTS_ID), 30)), "it is removed")
    d.close_market()
    good = again()
    back = until(lambda: d.red() > plain / 2, 60)
    d.shot("opened without the plug-in")
    add(bool(good and back) and DOTS in effects("Red"), f"the project opens without the plug-in, and keeps the effect: {effects('Red')}, red {d.red()}")
    d.open_market()
    d.push("^Install from File")
    d.choose(package)
    until(lambda: there(DOTS_ID), 60)
    d.close_market()
    drawn = until(lambda: d.red() < plain / 10, 60)
    size = d.ask(EFFECT + 'e.property("Dot Size").value')
    d.shot("installed again")
    add(bool(drawn) and str(size) == "40", f"installed again it draws at once, with Dot Size {size}")

    # A newer version, and back.
    d.open_market()
    d.push("^Installed$")
    d.push("^Install from File")
    d.choose(newer)
    now = until(lambda: d.rects(f"^Go Back to 1\\.0\\.0 {DOTS}$"), 30)
    d.settle()
    d.shot("a newer version from a file")
    add(bool(now) and "1.1.0" in version(DOTS_ID), f"a newer version from a file takes the place of the older one, which is offered: {version(DOTS_ID)}")
    if now:
        d.push(f"^Go Back to 1\\.0\\.0 {DOTS}$")
        now = until(lambda: not d.rects(f"^Go Back to 1\\.0\\.0 {DOTS}$"), 30)
        d.settle()
        d.shot("back to the older version")
        add(bool(now), "going back works")
    d.close_market()
    add(bool(until(lambda: d.red() < plain / 10, 60)), f"and the layer is still drawn with it: red {d.red()}")

    # Closed, and started again.
    d.ask(f"app.project.save(new File({slashes(saved)})); 'saved'")
    add(d.again(), "BAE closes when it is asked to, and starts again")
    d.open_market()
    d.push("^Installed$")
    d.settle()
    d.shot("after starting again")
    names = d.names("^Enabled ")
    want = {f"Enabled {n}" for n in ("Lower Thirds", "Stagger Layers", DOTS)}
    # (Beside what BAE brought along.)
    add(want <= names, f"all of it is still installed: {sorted(names)}")
    d.close_market()
    good = again()
    drawn = until(lambda: 0 <= d.red() < plain / 10, 60)
    d.shot("the project after starting again")
    add(bool(good and drawn), f"and the project is drawn with it: red {d.red()}")


def short(d, exe, out, results):
    """The least of it: all is there, one of BAE's own effects is used from its card and exported, a script is
    installed from the net, and both are there after a new start."""
    add, movie, saved = results.add, os.path.join(out, "market.mp4"), os.path.join(out, "market.bae")
    slashes = lambda path: json.dumps(path.replace("\\", "/"))  # noqa: E731
    effects = lambda: d.ask(COMP + 'var f = c.layer("Red").property("Effects"), s = []; for (var i = 1; i <= f.numProperties; i++) s.push(f.property(i).name); s.join()')  # noqa: E731
    begun = time.time()
    d.open_market()
    until(lambda: d.names("^Install (?!from )"), 30)
    print(f"the market is there after {time.time() - begun:.1f} s", flush=True)
    d.shot("the market")
    install, everything = listed()
    seen = set()
    d.top()
    for _ in range(14):
        seen |= {n for n in d.names(".") if n in everything}
        d.down()
    add(seen == everything, f"all {len(everything)} are there: {len(seen)}")
    d.top()
    d.push("^Install Stagger Layers$")
    until(lambda: d.rects("^Allow and Install$"), 30)
    d.push("^Allow and Install$")
    done = until(lambda: glob.glob(os.path.join(d.home, "**", "org.bae.stagger", "*", "bae-plugin.toml"), recursive=True), 60)
    add(bool(done), "a script is installed")
    d.close_market()
    d.ask(COMP + NONE + "c.openInViewer(); c.time = 0.6; c.layer('Red').selected = true; 'set'")
    d.settle()
    plain = until(d.red, 60) or 0
    d.open_market()
    d.search("halftone")
    d.push("^Add to Layer Halftone$")
    d.search("")
    d.close_market()
    drawn = until(lambda: "Halftone" in effects() and d.red() < plain / 10, 60)
    d.shot("the effect on a layer")
    add(bool(drawn), f"the button on a card puts an effect onto the layer, and it draws: red {plain} to {d.red()}")
    d.ask(COMP + f"var q = app.project.renderQueue; while (q.numItems) q.item(1).remove(); var r = q.items.add(c); r.timeSpanStart = 0.4; r.timeSpanDuration = 0.4; r.outputModule(1).file = new File({slashes(movie)}); 'set'")
    d.menu("Window", "Render Queue")
    d.settle()
    if not d.rects("^Render$"):
        d.menu("Window", "Render Queue")
    d.click("^Render$")
    done = until(lambda: os.path.isfile(movie) and str(d.ask("app.project.renderQueue.item(1).status == RQItemStatus.DONE")).lower() == "true", 300)
    d.shot("exported")
    add(bool(done) and os.path.getsize(movie) > 2000, f"a movie is exported: {os.path.getsize(movie) if os.path.isfile(movie) else 'none'} bytes")
    d.ask(f"app.project.save(new File({slashes(saved)})); 'saved'")
    until(lambda: os.path.exists(saved), 30)
    add(d.again(), "BAE closes, and starts again")
    d.ask(COMP + NONE + "c.openInViewer(); c.time = 0.6; 'set'")
    drawn = until(lambda: "Halftone" in effects() and 0 <= d.red() < plain / 10, 60)
    d.shot("after starting again")
    add(bool(drawn), f"the project is drawn with the effect after that: red {d.red()}, {effects()}")
    d.open_market()
    d.push("^Installed$")
    add("Enabled Stagger Layers" in d.names("^Enabled "), f"and the script is still installed: {sorted(d.names('^Enabled '))}")
    d.shot("still installed")
    d.close_market()


# What is typed, whether there is a button for it, and what is said then.
WRONG = [
    ("https://gitlab.com/someone/glow", False, r"only from repositories on github\.com"),
    ("https://me:secret@github.com/someone/glow", False, r"with a name or a password in it is not taken"),
    ("FELIXDAD/there-is-no-such-repository", True, r"GitHub has no FELIXDAD/there-is-no-such-repository"),
    ("FELIXDAD/BetterEffects@9.9.9", True, r"GitHub has no FELIXDAD/BetterEffects@9\.9\.9"),
    ("octocat/Hello-World", True, r"Nothing was released in octocat/Hello-World"),
    ("tj/n", True, r"This is not a BAE plug-in"),
    # (It has releases: BAE itself. That is no plug-in.)
    ("FELIXDAD/BetterEffects", True, r"^This is not a BAE plug-in"),
]


def repository(d, exe, out, results, good=None):
    """Somebody's repository on GitHub, its address typed into the search field. `good`: one that has the example
    `com.example.vignette`; None: only what goes wrong."""
    add, name = results.add, "Vignette"
    there = lambda: glob.glob(os.path.join(d.home, "**", "com.example.*", "*", "bae-plugin.toml"), recursive=True)  # noqa: E731
    select = lambda: d.ask(COMP + NONE + "c.openInViewer(); c.time = 0.6; c.layer('Red').selected = true; 'set'")  # noqa: E731
    effects = lambda: d.ask(COMP + 'var f = c.layer("Red").property("Effects"), s = []; for (var i = 1; i <= f.numProperties; i++) s.push(f.property(i).name); s.join()')  # noqa: E731
    button = lambda address: f"^Install {re.escape(address)}$"  # noqa: E731

    def said(pattern, seconds):
        found = until(lambda: d.names(pattern), seconds)
        return sorted(found)[0] if found else None

    d.open_market()
    if good:
        # Seen, and left alone: nothing comes by itself.
        address = good
        d.search(address)
        warned = said("Nobody at BAE has looked at it", 10)
        d.shot("before it is installed")
        time.sleep(6)
        add(bool(warned) and not there(), f"“{warned}”, and nothing is installed as long as nobody clicks")
        d.click(button(address))
        done = until(there, 90)
        d.settle()
        d.shot("installed from GitHub")
        add(bool(done), "after a click it is installed")
        d.push("^Installed$")
        d.settle()
        d.shot("where it is from")
        d.close_market()
        select()
        d.settle()
        # (Whether anything is another picture says nothing: the ring at the effect's centre is new, too. The effect makes
        # the red darker at the edges.)
        d.menu("Effect", "Stylize", name)
        until(lambda: name in effects(), 60)
        bright = until(lambda: d.edge() is not None and d.edge() < 245 and d.edge(), 90)
        d.settle()
        d.shot("the effect on a layer")
        add(bool(bright), f"it is in the menu at once, and it draws: {effects()}, red {bright} at the edge of the layer")
        d.open_market()
        d.push("^Installed$")
        d.push(f"^Remove\\.\\.\\. {name}$")
        d.push(f"^Remove {name}$")
        add(bool(until(lambda: not there(), 30)), "it is removed")
        d.close_market()
        back = until(lambda: (d.edge() or 0) > 245, 90)
        d.shot("removed")
        add(bool(back) and name in effects(), f"the layer is drawn without it, and keeps it: red {d.edge()} at the edge, {effects()}")
        d.open_market()

    for address, asks, says in WRONG:
        d.search(address)
        if asks:
            warned = said("Nobody at BAE has looked at it", 10)
            add(bool(warned) and bool(d.rects(button(address))), f"{address}: before anything is fetched it says “{warned}”")
            d.click(button(address))
        begun = time.time()
        text = said(says, 150)
        d.shot("wrong " + re.sub(r"\W+", " ", address).strip())
        add(bool(text), f"{address}: after {time.time() - begun:.0f} s it says “{text}”")
        if not text:
            print("the market names:", sorted(d.names("."))[:60], flush=True)
        if not asks:
            add(not d.rects("^Install .*(gitlab|glow|secret)"), f"{address}: and there is no button for it")
    add(not there(), "none of them left anything")

    # GitHub does not answer.
    address = "octocat/Spoon-Knife"
    d.search("")
    if d.net(False):
        d.search(address)
        d.click(button(address))
        begun = time.time()
        text = said("^GitHub does not answer", 150)
        d.shot("no connection")
        add(bool(text), f"without a connection, after {time.time() - begun:.0f} s: “{text}”")
        d.net(True)
        time.sleep(2)
    else:
        results.add(False, "the connection could not be taken away")

    # What carries a script asks first: who says no has nothing.
    d.search("Stagger")
    d.click("^Install Stagger Layers$")
    asked = until(lambda: d.rects("^Allow and Install$"), 30) and until(lambda: d.lit("^Allow and Install$"), 30)
    d.shot("what the script could do")
    d.click("^Cancel$")
    time.sleep(3)
    left = glob.glob(os.path.join(d.home, "**", "org.bae.stagger", "*", "bae-plugin.toml"), recursive=True)
    add(bool(asked) and not left and bool(d.rects("^Install Stagger Layers$")), "a script asks first, and who says no has nothing of it")
    d.close_market()


def edge(picture):
    """How bright the red solid of the comp is at its left edge, a quarter down; None where there is none."""
    w, pixels = picture.size[0], picture.getdata()
    red = [(i % w, i // w) for i, p in enumerate(pixels) if p[0] > 60 and p[0] > 3 * max(p[1], p[2]) + 20]
    if len(red) < 2000:
        return None
    left, top, bottom = min(x for x, _ in red), min(y for _, y in red), max(y for _, y in red)
    # (Past the handles, which are on the edge itself.)
    return picture.getpixel((left + 5, (top * 3 + bottom) // 4))[0]


def windows(exe, out, project, does=walk):
    """The window on Windows."""
    from plugin_market import Market, connection
    from bae_window import Bae, Results, U, write
    from bae_window import until as wait
    from PIL import Image, ImageChops, ImageGrab
    from presets import ask
    from use_mouse import RIGHT, VIEWER, press

    picture = os.path.join(out, "picture.png")
    Image.new("RGB", (120, 90), (255, 140, 0)).save(picture)

    class Windows(Market):
        def ask(self, script):
            return ask(self, script)

        def shot(self, name):
            self.bae.shot(name)

        def search(self, words):
            button = self.rect("^Install from File")
            self.hand.click((self.rect("^All Plug-ins$")[2] + 120, (button[1] + button[3]) / 2))
            self.settle(2)
            press("Ctrl+A")
            press("Delete")
            write(words)
            self.settle()

        def click(self, pattern):
            """Something outside the market."""
            self.hand.click(self.middle(pattern))
            self.settle()

        def lit(self, pattern):
            """Whether the blue button named so is to be seen on the screen, with the grey of its dialog on both sides.
            (Its name is there before its picture is.)"""
            for left, top, right, bottom in self.rects(pattern)[:1]:
                screen, y = ImageGrab.grab().convert("RGB"), int((top + bottom) / 2)
                r, g, b = screen.getpixel((int(left + 12), int(y + (bottom - top) / 4)))
                beside = [screen.getpixel((int(x), y)) for x in (left - 6, right + 4)]
                return b > 180 and b > r + 100 and b > g + 60 and all(max(c) < 60 and max(c) - min(c) < 12 for c in beside)
            return False

        def net(self, on):
            return connection(on)

        def top(self):
            self.hand.wheel(self.cards(), 40)
            self.settle(3)

        def down(self):
            self.hand.wheel(self.cards(), -3)
            self.settle(3)

        def viewer(self):
            return ImageGrab.grab().crop([int(v) for v in self.part(VIEWER)]).convert("RGB")

        def red(self):
            return sum(1 for p in self.viewer().getdata() if p[0] > 230 and p[1] < 30 and p[2] < 30)

        def edge(self):
            return edge(self.viewer())

        def differs(self, a, b):
            return ImageChops.difference(a, b).getbbox() is not None

        def number(self, name, value):
            """Types into the number of a parameter in the Effect Controls."""
            self.effect_controls()
            inside = (0, 100, 320, 725)
            row = self.rects(f"{name}", inside)
            if not row:
                return "no such row"
            left, top, right, bottom = min(row, key=lambda r: r[2] - r[0])
            y = (top + bottom) / 2
            beside = [n for n in self.panels.read() if n[2] <= y <= n[4] and n[4] - n[2] < 30 * self.bae.scale() and 120 * self.bae.scale() < n[1] < 320 * self.bae.scale()]
            x = (beside[0][1] + min(beside[0][3], beside[0][1] + 40)) / 2 if beside else 188 * self.bae.scale()
            self.hand.click((x, y))
            self.settle(2)
            press("Ctrl+A")
            write(value)
            press("Enter")
            self.settle()
            return f"clicked at {x:.0f}, {y:.0f}; the row names {beside[:4]}"

        def preset(self, name):
            self.find_effect(name)
            self.hand.click(self.middle(f"^{name}$", RIGHT), times=2)
            self.settle()

        def choose(self, path):
            dialog = wait(self.bae.dialog, 20, "window for a file")
            time.sleep(2)
            write(path)
            time.sleep(1)
            self.shot("a file is chosen")
            press("Enter")
            wait(lambda: not self.bae.dialog(), 20, None)
            return dialog

        def open_file(self, path):
            press("Ctrl+O")
            unsaved = lambda: self.rects("^Don.t Save$")  # noqa: E731
            wait(lambda: self.bae.dialog() or unsaved(), 20, None)
            if unsaved():
                self.click("^Don.t Save$")
            return self.choose(path)

        def dismiss(self):
            for _ in range(4):
                if not any(n[0] in ("Resolve Fonts", "OK", "Close Window") for n in self.panels.read()):
                    break
                press("Esc")
                time.sleep(2)

        def again(self):
            old = self.bae
            U.PostMessageW(old.window, 0x0010, 0, 0)
            try:
                old.process.wait(60)
            except subprocess.TimeoutExpired:
                old.shot("does not close")
                old.process.kill()
                return False
            os.replace(os.path.join(out, "bae.txt"), os.path.join(out, "bae first.txt")) if not old.log.close() else None
            new = Bae(exe, out, {"previews.cache_frames_when_idle": False}, home=self.home)
            new.shots = old.shots
            wait(new.endpoint, 60, "endpoint")
            new.prepared()
            new.front()
            self.__init__(new, picture)
            running[0] = new
            press("Esc")
            # (The welcome page has no panels: a project first.)
            self.open(os.path.join(out, "market.bae"))
            return True

        @property
        def home(self):
            return self.bae.home

    results = Results()
    running = [Bae(exe, out, {"previews.cache_frames_when_idle": False})]
    try:
        bae = running[0]
        wait(bae.endpoint, 60, "endpoint")
        bae.prepared()
        bae.front()
        d = Windows(bae, picture)
        print("comps:", d.open(project), flush=True)
        bae.front()
        d.scene()
        wait(lambda: d.rects("“Blue” · Duration Bar$"), 30, "layer in the Timeline")
        d.ready()
        does(d, exe, out, results)
    except BaseException:
        running[0].shot("stopped")
        running[0].process.kill()
        raise
    results.end(running[0])


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.path.insert(0, HERE)
    windows(*(os.path.abspath(a) for a in sys.argv[1:4]))
