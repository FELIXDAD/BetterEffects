"""Refuse appends to this test's own log, then restore and check recovery."""
import os
import stat
import sys
import time
from pathlib import Path
from card_gone import Session, COMP, made_file, open_project, until

exe, out = map(os.path.abspath, sys.argv[1:])
os.makedirs(out, exist_ok=True)
path = os.path.join(out, "Film.bae")
made_file(exe, path)
me = Session(exe, out)
app = me.bae
try:
    open_project(app, path)
    app.tool("script_run", source=COMP % "First")
    logs = until(lambda: list(Path(out).glob("**/updates/root/*.log")), 45, "writer log")
    assert logs
    app.shot("writing")
    def warning():
        return any("written to the shared folder" in row[0] or "没有写进共享文件夹" in row[0] for row in me.panels.read())
    assert not warning()
    for log in logs:
        log.chmod(stat.S_IREAD)
    try:
        app.tool("script_run", source=COMP % "Next")
        visible = until(warning, 45, "failed write warning")
        app.shot("blocked")
        assert visible
    finally:
        for log in logs:
            log.chmod(stat.S_IWRITE)
    recovered = until(lambda: not warning(), 90, "recovery")
    app.shot("after-permission")
    assert recovered
    time.sleep(2)
    app.shot("recovered")
    assert not warning() and any("Next" in name for name in app.comps())
finally:
    app.process.kill()
