"""Import a generated SVG from the Windows file picker and inspect the resulting composition."""
import os
import sys
import time
from pathlib import Path

from bae_window import Bae, CTRL, ENTER, HOME_NEW_PROJECT, click, press, until, write

SVG = """<svg xmlns="http://www.w3.org/2000/svg" width="63.5mm" height="160" viewBox="0 0 240 160">
  <rect x="4" y="4" width="232" height="152" rx="26" ry="12" fill="#204666"/>
  <svg x="24" y="16" width="192" height="128" viewBox="0 0 96 64">
    <circle cx="25" cy="27" r="13" fill="#f3a342"/>
    <path d="M5 56L48 14 62 30 74 24 92 56Z" fill="#63c7ba"/>
  </svg>
</svg>"""


def check(exe, out):
    os.environ["BAE_LANG"] = "zh"
    sample = out / "Mountain.svg"
    sample.write_text(SVG, encoding="utf-8")
    bae = Bae(str(Path(exe).resolve()), str(out))
    try:
        assert until(bae.endpoint, 75, "endpoint")
        time.sleep(6)
        bae.front()
        click(*bae.at_points(HOME_NEW_PROJECT))
        time.sleep(6)
        before = set(bae.comps())
        press(CTRL, ord("I"))
        assert until(bae.dialog, 30, "Import File")
        time.sleep(2)
        write(str(sample))
        time.sleep(1)
        press(ENTER)
        assert until(lambda: not bae.dialog(), 35, "closed picker")
        found = until(lambda: set(bae.comps()) - before, 60, "new composition")
        assert found, "No composition"
        layers = bae.layers()
        print("imported", found, layers, flush=True)
        assert any(p.startswith(comp + "/") for p in layers for comp in found), layers
        reply = bae.tool("script_run", source="""
            var result = "";
            for (var j=1; j<=app.project.numItems; j++) {
              var item=app.project.item(j);
              if (item instanceof CompItem && item.name.indexOf("Mountain") >= 0) {
                item.openInViewer();
                result="Mountain "+item.width+"x"+item.height;
                break;
              }
            }
            result;
        """)
        print(reply[:300], flush=True)
        assert "Mountain 240x160" in reply, reply[:300]
        bae.prepared(120)
        time.sleep(6)
        bae.shot("composition")
        print("RESULT ok SVG physical width 63.5 mm gives a 240x160 composition with layers", flush=True)
        print("RESULT failed: 0", flush=True)
    except Exception:
        bae.shot("failure")
        print("RESULT failed: 1", flush=True)
        raise
    finally:
        bae.process.kill()
        bae.process.wait(20)
        bae.log.close()


if __name__ == "__main__":
    folder = Path("out/probe_svg").resolve()
    folder.mkdir(parents=True, exist_ok=True)
    check(sys.argv[1], folder)
