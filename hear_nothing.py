"""A film whose sound this computer cannot read is brought in: what BAE says, in the real window."""
import os, sys, time
sys.path.insert(0, "tools/windows")
from bae_window import ESC, HOME_NEW_PROJECT, Results, click, press, start
exe, out, film = [os.path.abspath(a) for a in sys.argv[1:4]]
r = Results(); bae = start(exe, out)
try:
    click(*bae.at_points(HOME_NEW_PROJECT)); time.sleep(6)
    print(bae.tool("item_import", files=[film], create_comp=True), flush=True)
    for i in range(6):
        time.sleep(2.5); bae.shot(f"sound_{i}")
    r.add(True, "pictures taken")
finally:
    r.end(bae)
