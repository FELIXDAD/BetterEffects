"""A self-contained CEP page invoking the repository's own sample general plug-in."""
from pathlib import Path
import json
import os
import shutil
import sys
import time
from PIL import ImageGrab
from bae_window import Bae, until
from use_mouse import Mouse
from extension_pages import make
from panel_checks import unsigned
from plugin_menus import COMMAND, SETTINGS, in_the_menus, says_what_it_is, windows_called, said_in

assert os.environ.get("GITHUB_ACTIONS")=="true"
root=Path("work-menu").resolve()
out=Path("screenshots").resolve()
out.mkdir(exist_ok=True)
home=root/"home"
(home/"config").mkdir(parents=True)
plugins=root/"Plug-ins"
plugins.mkdir()
installed=plugins/"stays.aex"
shutil.copy(sys.argv[2],installed)
says_what_it_is(str(installed))
log=root/"stays.txt"
os.environ.update(BAE_AEX_PLUGIN_PATH=str(plugins),BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_TEST_STAYS=str(log),BAE_TEST_STAYS_COMMAND="1")
record=root/"reply.txt"
ext=Path(make(str(home),{"menu":(28,113,139)}," ",480))
html="""<!doctype html><meta charset="utf-8"><style>
body {background:#1c718b;color:white;font:18px/1.6 "Segoe UI";margin:26px}
</style><h2>Plug-in command</h2><p id="id">Looking up the command…</p><p id="done"></p>
<script>
var cepApi=window.__adobe_cep__;
var start=performance.now();
cepApi.evalScript("String(app.findMenuCommandId('BAE Stays'))",function(id) {
  document.getElementById("id").textContent='BAE Stays   #'+id;
  cep.fs.writeFile(DEST,'lookup '+id);
  if(Number(id)>0) cepApi.evalScript("app.executeCommand("+Number(id)+");'executed'",function(result){
    document.getElementById("done").textContent=result;
    cep.fs.writeFile(DEST,id+' '+result+' '+Math.round(performance.now()-start)+'ms');
  });
});
</script>"""
(ext/"menu.html").write_text(html.replace("DEST",json.dumps(str(record))),encoding="utf-8")
old=unsigned("1")
bae=None
try:
    bae=Bae(str(Path(sys.argv[1]).resolve()),str(root),dict(SETTINGS,**{"appearance.language":"en","startup_repair.enable_home_screen":False}),"info",str(home))
    assert until(bae.endpoint,90,"endpoint")
    bae.prepared(120)
    bae.front()
    there=until(lambda: in_the_menus(bae.window),90,None)
    print("RESULT registered",there,flush=True)
    assert there and there[2],there
    m=Mouse(bae,"")
    m.menu("Window","Extensions","Cover menu")
    win=until(lambda: windows_called("BaeTestStays"),35,None)
    time.sleep(2)
    ImageGrab.grab().save(out/"plugin-command.png")
    answer=record.read_text(encoding="utf-8-sig") if record.exists() else ""
    print("RESULT lookup and call",answer,"window",win,"commands",said_in(log).count("command"),flush=True)
    assert win and "executed" in answer and int(answer.split()[0])>0 and said_in(log).count("command")==1
finally:
    if bae:
        bae.process.kill()
        bae.process.wait(15)
    unsigned(old)
