"""Walk the signed catalog, using the same private BAE_HOME in both launches."""
from pathlib import Path
import os
import subprocess
import sys
import time
import urllib.request

from market_desktop import OUT, ROOT, PANEL, PEN, Desktop, note, press, until
from market_examples import align, draw
from market_store import uninstall
from market_store import (
    after_restart, browse, check_both, compass, decline, decline_wider_access, install, offline, update,
)

FLOW = Path(__file__).with_name("flow.py")
CATALOG = "http://127.0.0.1:8137/catalog.signed"


def switch(which):
    subprocess.run([sys.executable, str(FLOW), "switch", "out", str(which)],
                   check=True, timeout=30)
    note("switch", requested=str(which))


def live():
    try:
        with urllib.request.urlopen(CATALOG, timeout=2) as response:
            return response.status == 200 and len(response.read()) > 60
    except OSError:
        return False


def walk(ui, disconnect, reconnect):
    if not ui.run("start", ui.start):
        return
    for step, action in [
        ("browse", browse),
        ("install-panel", lambda u: install(u, PANEL)),
        ("install-tool", lambda u: install(u, PEN)),
        ("installed", lambda u: check_both(u, "1.0.0", "installed")),
        ("open-panel", align), ("use-tool", draw),
        ("check-update", lambda u: update(u, lambda: switch(2))),
        ("remove-restore", compass),
    ]:
        if not ui.run(step, lambda: action(ui)):
            # Discard only the pending prompt, never grant permissions as recovery.
            if ui.app.process.poll() is not None:
                return
            press("Esc")
            time.sleep(.45)
    ui.run("exit", ui.stop)
    if not ui.run("restart", ui.start):
        return
    ui.run("persistence", lambda: after_restart(ui))
    def disconnected():
        switch("offline")
        assert not live(), "catalog unexpectedly served successfully"
        disconnect()
        assert not live(), "test catalog listener still reachable"
        offline(ui)
    ui.run("offline", disconnected)
    ui.run("offline-panel", lambda: align(ui))
    reconnect()
    ui.run("extra-access", lambda: decline_wider_access(ui, lambda: switch(3)))
    ui.run("uninstall", lambda: uninstall(ui))
    ui.run("exit-reconnected", ui.stop)


def main():
    assert os.environ.get("GITHUB_ACTIONS") == "true" and os.name == "nt"
    assert os.environ["BAE_MARKET_CATALOG"] == CATALOG
    OUT.mkdir(exist_ok=True)
    home = (ROOT / "out" / "home").resolve()
    os.environ.update(BAE_HOME=str(home), BAE_LANG="en")
    ui = Desktop(ROOT / "target/debug/bae.exe", home)
    with (OUT / "catalog.log").open("w", encoding="utf-8") as log:
        process = None
        def disconnect():
            nonlocal process
            if process and process.poll() is None:
                process.terminate()
                process.wait(timeout=8)
                note("catalog-stopped", pid=process.pid)
        def reconnect():
            nonlocal process
            disconnect()
            switch(2 if process else 1)
            process = subprocess.Popen([sys.executable, "-u", str(FLOW), "serve", "out"],
                                       stdout=log, stderr=subprocess.STDOUT)
            until(live, 20, "test catalog did not start")
            assert process.poll() is None
            note("catalog-started", pid=process.pid)
        try:
            reconnect()
            walk(ui, disconnect, reconnect)
            if ui.app is None:
                from market_tabs import exercise
                switch(2)
                exercise(ui)
        finally:
            try:
                ui.stop(clean=False)
            finally:
                disconnect()
                ui.report()
    assert not ui.failures, ui.failures


if __name__ == "__main__":
    main()
