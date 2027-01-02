"""Exercise the unpacked program on a disposable Mac desktop."""
import hashlib
import json
from pathlib import Path
import sys
import time
from seal_cases import Walk
from seal_ui import check, wait

import os
if sys.platform!="darwin" or os.getenv("GITHUB_ACTIONS")!="true":
    raise SystemExit("Use a hosted Mac desktop only")
exe = Path(sys.argv[1]).resolve()
out = Path("shots",sys.argv[2]).resolve()
walk = Walk(exe, out)
try:
    if sys.argv[2] == "roundtrip":
        project = out / "Store.bae"
        walk.scene(name="Roundtrip")
        first = walk.app.process
        check(walk.app.rows() and first.poll() is None, "no live window")
        walk.shot("created")
        query = '''(function () {
          var found = [];
          for (var i = 1; i <= app.project.numItems; i++) {
            var c = app.project.item(i);
            if (c.name == "Roundtrip") {
              found.push([c.name,c.width,c.height,c.duration,c.frameRate,c.numLayers,c.layer(1).name].join("|"));
            }
          }
          return found.join(";");
        })();'''
        data = walk.js(query)
        check(data == "Roundtrip|640|360|2|25|1|Red", data)
        walk.save_as(project)
        wait(lambda: project.stat().st_size > 0, "project bytes", 40)
        walk.shot("stored")
        walk.stop(graceful=True)
        check(first.returncode == 0, first.returncode)
        (out / "bae.txt").rename(out / "original.txt")
        digest = hashlib.sha256(project.read_bytes()).hexdigest()
        walk.open()
        check(walk.app.rows() and walk.app.process.poll() is None, "second window")
        walk.read_project(project)
        got = walk.js(query)
        walk.shot("reopened")
        check(got == data, (data, got))
        check(hashlib.sha256(project.read_bytes()).hexdigest() == digest, "project changed on open")
        print("RESULT ok", data, digest, first.pid, walk.app.process.pid, flush=True)
    elif sys.argv[2] == "market":
        print("RESULT ok", walk.extension(), flush=True)
    else:
        raise ValueError(sys.argv[2])
except Exception:
    if walk.app:
        walk.shot("problem")
    raise
finally:
    walk.stop()
