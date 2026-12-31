"""Exercise Project Settings through real input on the dedicated Windows runner."""
import os
import sys
import time
import traceback
from pathlib import Path
from seal_ui import Desktop, mid, wait

failed = []
for locale, title in [("en", "Keep Edit History"), ("zh", "保留编辑历史")]:
    os.environ["SEAL_LANG"] = locale
    folder = Path("proof", locale).resolve()
    app = Desktop(Path(sys.argv[1]).resolve(), folder)
    try:
        app.open()
        app.key("Ctrl+Alt+Shift+K")
        app.box("^" + title + "$", seconds=25)
        app.shot("settings")
        ui = app.d.panels
        def combo():
            root = ui.a.ElementFromHandle(ui.window)
            found = root.FindAllBuildCache(4, ui.a.CreateTrueCondition(), ui.request)
            for i in range(found.Length):
                item = found.GetElement(i)
                if item.CachedControlType == 50003 and item.CachedName == title:
                    r = item.CachedBoundingRectangle
                    return (r.left, r.top, r.right, r.bottom)
        def picker():
            target = combo()
            if target:
                return target
            # Some UIA bridges expose the current value in place of the label.
            labels = app.find("^" + title + "$")
            labels.sort()
            if len(labels) >= 2:
                return labels[-1]
            if labels:
                left, top, right, bottom = labels[0]
                return (right + 15, top, right + 50, bottom)
        box = wait(picker, "history combo", 15)
        app.click(mid(box))
        time.sleep(1.0)
        app.shot("choices")
        for period in (["1 小时", "1 天", "7 天"] if locale == "zh" else ["1 Hour", "1 Day", "7 Days"]):
            app.box("^" + period + "$", seconds=10)
        app.key("Esc")
        time.sleep(.6)
        app.key("Esc")
        print(locale, "real Project Settings opened, picker located and clicked")
    except Exception:
        traceback.print_exc()
        failed.append(locale)
        if app.app:
            app.shot("failed")
    finally:
        app.stop()
if failed:
    raise SystemExit("Picker failed for " + ", ".join(failed))
