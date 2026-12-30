"""On the test desktop, change the resident's state with no keyboard or mouse events."""
from pathlib import Path
import os, shutil, sys, time
from plugin_menus import Bae, in_the_menus, says_what_it_is, until
exe, dll, out = [Path(p).resolve() for p in sys.argv[1:]]
plugins = out/"plugins"
plugins.mkdir(parents=True)
plugin = plugins/"stays.aex"
shutil.copy(dll, plugin)
says_what_it_is(str(plugin))
log=out/"idle.txt"
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins), BAE_AEX_ONLY_PLUGIN_PATH="1", BAE_TEST_STAYS=str(log))
bae=Bae(str(exe),str(out),{"appearance.language":"en"})
try:
    until(bae.endpoint,90,"endpoint")
    bae.prepared()
    enabled=lambda: (in_the_menus(bae.window) or (None,None,None))[2]
    assert until(lambda: enabled() is True,60,"command loaded")
    bae.shot("home")
    for state in ("off","on"):
        start=time.perf_counter()
        log.with_suffix("."+state).touch()
        until(lambda: state in log.read_text().splitlines(),15,"idle callback")
        told=time.perf_counter()
        assert state in log.read_text().splitlines()
        while enabled() != (state=="on") and time.perf_counter()-told<4:
            time.sleep(.025)
        print(state, "elapsed ms", round((time.perf_counter()-start)*1000),in_the_menus(bae.window),flush=True)
        assert enabled()==(state=="on")
finally:
    bae.process.kill()
    bae.process.wait()
    bae.log.close()
