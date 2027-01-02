"""Real-window Production checks. Use a disposable copy of docs/trial/demo/演示.bae.

Launch better with bae-shell/preview-tour, an isolated BAE_HOME, a 1440x900
window and BETTER_TOUR pointing to an empty file. After startup, run this script
with that file as its argument. Only the test window receives events.
"""

from itertools import count
import json
from pathlib import Path
import re
import sys
import time

def check_table():
    root = Path(__file__).resolve().parents[3]
    reference = json.loads((root / "docs/reference/pr/shortcuts.json").read_text(encoding="utf-8"))
    path = root / "crates/bae-ui/src/workbench/suite/input/BetterProduction.json"
    bindings = json.loads(path.read_text(encoding="utf-8"))["bindings"]
    scopes = {
        "应用程序": "application",
        "“音频轨道混合器”面板": "mixer",
        "作品面板": "production",
        "元数据面板": "metadata",
        "历史记录面板": "history",
        "媒体浏览器面板": "media",
        "效果控件面板": "controls",
        "效果面板": "effects",
        "文本面板": "text",
        "时间轴面板": "timeline",
        "节目监视器面板": "program",
        "项目面板": "project",
    }
    expected = {}
    for item in reference["shortcuts"] + reference["fileOnly"]:
        context = scopes[item["scope"]] if "scope" in item else item["context"].lower()
        shortcut = item["shortcut"].replace("Ctrl+", "Cmd+").replace("Page ", "Page")
        expected.setdefault("edit." + context, {})[item["command"]] = shortcut
    if bindings != expected:
        raise ValueError("Production bindings differ from the measured reference")
    print(sum(map(len, bindings.values())), "reference bindings match")


if sys.argv[1:] == ["--table"]:
    check_table()
    sys.exit(0)

tour = Path(sys.argv[1])
serial = count(time.monotonic_ns())
frame = 705600000 // 25
failures = []
passed = []


def send(command, delay=0.18):
    line = f"{next(serial)} {command}"
    tmp = tour.with_suffix(".next")
    tmp.write_text(line, encoding="utf-8")
    tmp.replace(tour)
    time.sleep(delay)
    return line


def inspect(*commands):
    for command in commands:
        send(command)
    expected = send("inspect", 0.04)
    for _ in range(120):
        try:
            state = json.loads(tour.with_suffix(".status.json").read_text(encoding="utf-8"))
            if state["request"].strip() == expected:
                return state
        except (FileNotFoundError, json.JSONDecodeError):
            pass
        time.sleep(0.04)
    raise TimeoutError(expected)


def check(name, ok, state):
    (passed if ok else failures).append(name)
    if not ok:
        print("FAIL", name, {k: state.get(k) for k in
                            ("parts", "cursor", "time", "revision", "hover", "workspace")},
              {p: v for p, v in state.get("values", {}).items() if "/video_2/" in p},
              [row for row in state["labels"] if row[2] > 535 and row[1] > 451][:16], flush=True)


def clips(state):
    return [path for kind, path, *_ in state["items"] if kind == "Clip"]


def selected(state):
    return set(clips(state)).intersection(state["parts"])


def x_of(state, label):
    return next((x for text, x, y in state["labels"] if text == label and y > 640 and x > 640), -1)


def ruler(state):
    ticks = [(int(t[6:8]) + int(t[9:]) / 25, x) for t, x, y in state["labels"]
             if abs(y - 561) < 2 and x > 640 and re.fullmatch(r"00:00:\d\d:\d\d", t)]
    first, last = min(ticks), max(ticks)
    scale = (last[1] - first[1]) / (last[0] - first[0])
    # Labels start at their ticks. Their centers are about 30 points farther right.
    return scale, first[1] - first[0] * scale - 30


def selection():
    # PR-TIMELINE-001, 051, 194. Select on press, without a model edit.
    initial = inspect("V", "click 751 605")
    s = inspect("down 747 657")
    check("press selects", s["down"] and len(selected(s)) == 1, s)
    s = inspect("move 748 657", "up 748 657")
    check("one point jitter", s["revision"] == initial["revision"], s)
    s = inspect("shift-click 952 657")
    check("extend selection", len(selected(s)) == 2, s)
    s = inspect("click 777 605")
    check("clear without undo", not selected(s) and s["revision"] == initial["revision"], s)
    # Outer edges of the asymmetric trim range, excluding the fade handles.
    for x, cursor in [(843, "Default"), (847, "ResizeHorizontal"),
                      (865, "ResizeHorizontal"), (869, "Default")]:
        s = inspect(f"move {x} 657")
        check(f"hit {x}", s["cursor"] == cursor, s)
    s = inspect("cmd-click 854 657")
    check("two-sided trim", len(selected(s)) == 2, s)
    s = inspect("click 738 605", "N", "down 853 657")
    check("roll", len(selected(s)) == 2, s)
    s = inspect("move 813 657", "Escape", "up 813 657")
    check("cancel roll", s["revision"] == initial["revision"], s)
    s = inspect("B", "down 850 657")
    check("ripple", len(selected(s)) == 1, s)
    s = inspect("move 822 657", "Escape", "up 822 657", "V")
    check("cancel ripple", s["revision"] == initial["revision"], s)
    s = inspect("H", "move 750 658")
    check("hand", s["cursor"] == "Grab", s)
    s = inspect("Z")
    check("zoom tool", s["cursor"] == "ZoomIn", s)
    s = inspect("V")
    check("selection tool", s["cursor"] == "Default", s)


def drag():
    # PR-TIMELINE-239/240. Move the last title left, snap to a known
    # playhead at 7 s (x=1006). A draft is visible before mouse-up.
    initial = inspect("V", "click 1006 579", "click 727 605")
    x = x_of(initial, "字幕 03")
    s = inspect("down 1140 657", "move 1091 657")
    check("in-flight preview", s["revision"] == initial["revision"] and
          abs(x_of(s, "字幕 03") - x + 51) <= 2, s)
    s = inspect("move 1099 657")
    check("clip snaps at ten", abs(x_of(s, "字幕 03") - x + 51) <= 2, s)
    s = inspect("move 1105 657")
    check("clip free at sixteen", abs(x_of(s, "字幕 03") - x + 35) <= 2, s)
    s = inspect("move 1099 657", "up 1099 657")
    check("commit on release", s["revision"] != initial["revision"] and
          abs(x_of(s, "字幕 03") - x + 51) <= 2, s)
    s = inspect("click 730 605", "Cmd+Z")
    check("one undo despite deselection", abs(x_of(s, "字幕 03") - x) <= 1, s)
    s = inspect("down 1140 657", "move 1100 657", "Escape", "up 1100 657")
    check("cancel move", abs(x_of(s, "字幕 03") - x) <= 1, s)
    s = inspect("C", "move 1012 657")
    check("razor cursor", s["cursor"] == "Crosshair", s)
    s = inspect("click 1012 657")
    check("razor split", len(clips(s)) == len(clips(initial)) + 1, s)
    s = inspect("Cmd+Z", "V")
    check("one undo for split", set(clips(s)) == set(clips(initial)), s)


def numeric():
    # PR-TIMELINE-045..049. Digits outside an editor, cancellation,
    # replacement, relative input, and cumulative displacement.
    initial = inspect("click 730 605")
    s = inspect("text 123")
    check("main digits ignored", s["time"] == initial["time"] and
          not any(t == "123" for t, *_ in s["labels"]), s)
    s = inspect("Pad1", "text 23")
    check("keypad entry", any(t == "123" for t, *_ in s["labels"]), s)
    s = inspect("Tab")
    check("tab cancels", s["time"] == initial["time"] and
          not any(t == "123" for t, *_ in s["labels"]), s)
    s = inspect("click 491 538", "text 204", "Escape")
    check("escape cancels", s["time"] == initial["time"] and s["workspace"] == "edit", s)
    s = inspect("click 491 538", "text 204", "Enter")
    check("replace timecode", s["time"] == 54 * frame, s)
    s = inspect("click 491 538", "text +10", "Enter")
    check("relative frames", s["time"] == 64 * frame, s)
    s = inspect("down 491 538", "move 501 538", "move 521 538", "up 521 538")
    check("scrub 30 points", abs(s["time"] // frame - 94) <= 1, s)
    s = inspect("down 956 577")
    check("ruler seeks on press", s["down"] and abs(s["time"] // frame - 150) <= 1, s)
    s = inspect("up 956 577", "Right")
    check("frame step", abs(s["time"] // frame - 151) <= 1, s)


def editing():
    # Read the evaluated clip boundaries in addition to the painted draft.
    def bounds(state):
        def read(path):
            values = state["values"][path]
            # Like bae_edit::query::clip, omitted times are zero.
            def at(key):
                return values.get(key, {}).get("value", 0)
            return tuple(round((at("anchor") + at(edge)) / frame)
                         for edge in ("head", "tail"))
        return sorted(read(p) for p in clips(state) if "/video_2/" in p)

    initial = inspect("V", "click 1006 579", "click 727 605")
    base = bounds(initial)
    check("fixture cuts", base == [(0, 100), (100, 200), (200, 300)], initial)
    # PR-TOOLS-217..222. Six points are inside the razor's snap
    # range, ten are outside, although a dragged clip would snap there.
    for offset, snapped in [(6, True), (10, False), (-10, False)]:
        s = inspect("C", f"click {1006 + offset} 657")
        actual = bounds(s)
        cut = initial["time"] // frame
        check(f"razor snap {offset}", len(actual) == 4 and
              (actual[1][1] == cut) == snapped, s)
        if actual != base:
            s = inspect("Cmd+Z")
            check(f"restore razor {offset}", bounds(s) == base, s)
    # The demo has continuous video on V1. Sync Lock prevents closing
    # a gap on V2 until the other track is excluded (PR-TOOLS-148).
    ripple = ("B", "down 850 657", "move 809 657", "up 809 657")
    s = inspect(*ripple)
    check("sync lock protects video", bounds(s) == [(0, 80), (100, 200), (200, 300)], s)
    if bounds(s) != base:
        s = inspect("Cmd+Z")
        check("one undo protected trim", bounds(s) == base, s)
    s = inspect("click 540 706", *ripple)
    check("ripple downstream", bounds(s) == [(0, 80), (80, 180), (180, 280)], s)
    if bounds(s) != base:
        s = inspect("Cmd+Z")
        check("one undo ripple", bounds(s) == base, s)
    send("Cmd+Z")  # restore V1 sync lock
    s = inspect("V", "down 850 657", "move 809 657", "up 809 657")
    check("regular trim keeps gap", bounds(s) == [(0, 80), (100, 200), (200, 300)], s)
    if bounds(s) != base:
        s = inspect("Cmd+Z")
        check("one undo trim", bounds(s) == base, s)
    s = inspect("V", "click 1140 657", "Alt+Right")
    check("one frame nudge", bounds(s)[-1] == (201, 301), s)
    if bounds(s) != base:
        s = inspect("Cmd+Z")
        check("undo nudge", bounds(s) == base, s)
    s = inspect("S", "down 1140 657", "move 1099 657", "up 1099 657")
    check("disable snapping", bounds(s)[-1][0] == 180, s)
    if bounds(s) != base:
        s = inspect("Cmd+Z")
    s = inspect("S", "click 772 605")
    check("restore snap and timeline", bounds(s) == base, s)


def opening():
    s = inspect("V", "click 777 605", "right-click 746 656")
    check("context selects clip", len(selected(s)) == 1, s)
    send("Escape", 0.45)
    send("click 745 702", 0.09)
    send("click 745 702", 0.72)
    s = inspect()
    check("open clip source", s["workspace"] == "motion", s)
    send("Escape", 0.72)
    s = inspect()
    check("return from source", s["workspace"] == "edit", s)


def shuttle():
    # PR-TIMELINE-005..008. Distinguish a tap from an OS repeat and
    # a release while the stop key remains down.
    initial = inspect("click 890 579", "keydown K")
    s = inspect("L")
    check("K and L step", s["time"] == initial["time"] + frame, s)
    s = inspect("J")
    check("K and J step", s["time"] == initial["time"], s)
    send("keydown L", 0.75)
    s = inspect("keyup L")
    check("slow shuttle", frame < s["time"] - initial["time"] < 15 * frame, s)
    stopped = inspect("keyup K")
    check("release stops", stopped["time"] == s["time"], stopped)
    send("L", 0.45)
    forward = inspect("K")
    check("L advances", forward["time"] > stopped["time"], forward)
    send("J", 0.45)
    reverse = inspect("K")
    check("J reverses", reverse["time"] < forward["time"], reverse)


def project():
    # PR-PROJECT-144..153, 157..164. Hovering the timeline must
    # not redirect subsequent shortcuts away from the focused bin.
    initial = inspect("V", "click 740 605", "click 79 612")
    s = inspect("move 751 657", "Home")
    check("home stays in project", len(s["parts"]) == 1 and
          s["time"] == initial["time"] and s["parts"] != initial["parts"], s)
    first = s["parts"]
    s = inspect("Left")
    check("no wrap", s["parts"] == first, s)
    s = inspect("Right")
    check("project right", len(s["parts"]) == 1 and s["parts"] != first and
          s["time"] == initial["time"], s)
    second = s["parts"]
    s = inspect("Shift+Down")
    check("project extend", len(s["parts"]) == 2 and second[0] in s["parts"], s)
    s = inspect("Shift+Up")
    check("project shrink", s["parts"] == second, s)
    s = inspect("Shift+Up", "Shift+Down")
    check("reverse project range", s["parts"] == second, s)
    s = inspect("End", "PageUp")
    check("project page", s["parts"] == first and s["time"] == initial["time"], s)
    s = inspect("Cmd+PageDown")
    check("project icons", s["parts"] == first and
          not any(t == "名称" and x < 380 for t, x, _ in s["labels"]), s)
    s = inspect("=")
    check("project zoom leaves timeline alone", abs(ruler(s)[0] - ruler(initial)[0]) < 1, s)
    s = inspect("-", "Cmd+PageUp")
    check("project list", s["parts"] == first and
          any(t == "名称" and x < 380 for t, x, _ in s["labels"]), s)
    s = inspect("click 740 605", "move 90 602", "Home")
    check("timeline home", s["time"] == 0, s)


def navigation():
    # PR-TIMELINE-270..275. Reconstruct the ruler from its painted labels.
    initial = inspect("click 942 578")
    scale, start = ruler(initial)
    s = inspect("=")
    larger, origin = ruler(s)
    check("keyboard zoom", abs(larger / scale - 2) < 0.02 and
          abs(origin + larger * s["time"] / (25 * frame) - 970) < 3, s)
    s = inspect("-")
    normal, left = ruler(s)
    check("keyboard restore", abs(normal - scale) < 1 and abs(left - start) < 2, s)
    s = inspect("alt-wheel 1040 657 0 2")
    after, origin = ruler(s)
    check("wheel anchor", after > normal and
          abs((1040 - left) / normal - (1040 - origin) / after) * normal < 3, s)
    s = inspect("middle-down 983 657", "move 947 657", "middle-up 947 657")
    panned, shifted = ruler(s)
    check("middle pan", abs(panned - after) < 1 and abs(shifted - origin + 36) < 3, s)
    s = inspect("shift-wheel 997 657 0 -1")
    scrolled, edge = ruler(s)
    check("shift wheel", abs(scrolled - after) < 1 and edge < shifted, s)
    s = inspect("scroll 997 657 12 0")
    final, new = ruler(s)
    check("horizontal trackpad", abs(final - scrolled) < 1 and new > edge, s)
    s = inspect("Backslash")
    check("fit", abs(ruler(s)[0] - scale) < 1, s)


send("3", 0.8)
start = inspect()
if (start["workspace"], start["width"], start["height"], len(clips(start))) != ("edit", 1440, 900, 6):
    raise RuntimeError("The test expects the unmodified trial timeline at 1440x900")
for scenario in (selection, drag, numeric, navigation, project, shuttle, editing, opening):
    if len(sys.argv) == 2 or scenario.__name__ in sys.argv[2:]:
        scenario()
print(f"{len(passed)} passed, {len(failures)} failed", failures)
sys.exit(bool(failures))
