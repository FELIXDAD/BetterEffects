"""Declare each injected name with three types of lexical binding in real WebView2."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

from panel_checks import PANEL, unsigned

exe = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
base = (Path(PANEL) / "CSXS/manifest.xml").read_text(encoding="utf-8")
names = "gc Buffer __adobe_cep__ __baeSocket __bae_cep __dirname __filename cep cep_node clearImmediate global module process require setImmediate".split()
prior = unsigned("1")
try:
    for kind in ("const", "let", "class"):
        home = out/kind
        panel = home/"data/CEP/extensions/org.bae.checks"
        (panel/"CSXS").mkdir(parents=True)
        (panel/"CSXS/manifest.xml").write_text(base, encoding="utf-8")
        said = panel/"result.txt"
        declarations = " ".join(f"class {n} {{}}" if kind == "class" else f"{kind} {n} = 1;" for n in names)
        page = """<!DOCTYPE html><script>
        window.save = function(text) { window.cep.fs.writeFile(%s, text); };
        window.onerror = function(msg) { window.save(msg); };
        </script><script>%s
        window.save(typeof window.require === "function" && typeof window.__adobe_cep__.evalScript === "function" ? "ok" : "missing bridge");
        </script>""" % (json.dumps(str(said)), declarations)
        (panel/"index.html").write_text(page, encoding="utf-8")
        with open(home/"bae.log", "wb") as log:
            app = subprocess.Popen([str(exe), "--log", "info"], stdout=log, stderr=log, env={**os.environ, "BAE_HOME": str(home)})
            try:
                until = time.time() + 55
                while not said.exists() and app.poll() is None and time.time() < until:
                    time.sleep(.5)
            finally:
                app.kill()
                app.wait()
        print(kind, len(names), said.read_text(encoding="utf-8-sig") if said.exists() else "no reply", flush=True)
finally:
    unsigned(prior)
for kind in ("const", "let", "class"):
    assert (out/kind/"data/CEP/extensions/org.bae.checks/result.txt").read_text(encoding="utf-8-sig") == "ok", kind
