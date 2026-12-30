"""Only on the isolated Windows test desktop. A new CEP page with a known script error."""
from pathlib import Path
import json
import sys
import time

sys.path.insert(0,"tools/windows")
from extension_pages import make, FIELD
from bae_window import Bae, until
from use_mouse import Mouse
from panel_checks import unsigned
from press_keys import press

exe,root = map(lambda arg:Path(arg).resolve(),sys.argv[1:])
home = root / "home"
(home / "config").mkdir(parents=True)
folder = Path(make(str(home), {"diagnostic": (38,51,74)}, FIELD, 290))
calls = """app.project app.project.activeItem app.project.renderQueue app.project.file app.project.items
app.project.selection app.project.toolType app.project.workingSpace app.project.bitsPerChannel
app.project.importFile app.project.importFileWithDialog app.project.expressionEngine
app.project.autoFixExpressions app.project.itemByID app.project.layerByID app.project.reduceProject
app.activeViewer app.isRenderEngine app.settings app.preferences app.effects app.fonts
app.fonts.allFonts app.fonts.getFontsByPostScriptName app.findMenuCommandId app.executeCommand
app.scheduleTask app.cancelTask app.beginSuppressDialogs app.endSuppressDialogs app.version
app.language app.isoLanguage app.buildName app.buildNumber app.path app.newProject app.open
File.fs Folder.temp Folder.userData Folder.appData Folder.myDocuments Folder.current
system.callSystem system.osName system.machineName system.userName $.os $.locale $.fileName
$.evalFile $.global $.engineName JSON.parse JSON.stringify BridgeTalk ExternalObject Socket""".split()
probe = "var tests = []; function inspect(n,f){try{var v=f(); tests.push(n+' '+(v===null?'null':typeof v));}catch(e){tests.push(n+' inaccessible');}}"
for name in calls:
    probe += 'inspect(' + json.dumps(name) + ',function(){return ' + name + ';});'
probe += "tests.join('\\n')"
check = """function startPanel(){return app.project.probeMissing.settings;}
try {app.project.optionalFeature.present;}catch(e){}
try {app.project.anotherProbe.present;}catch(e){}
try {startPanel('private-value');}catch(e){alert('0'+e);}
try {app.project.afterAlert.present;}catch(e){}
'caught'"""
html = """<!doctype html><meta charset="utf-8"><style>body{background:#26334a;color:white;font:16px sans-serif}</style>
<div id="status">Reading host APIs</div><script>
__adobe_cep__.evalScript(PROBE,function(answer){
 cep.fs.writeFile(DEST,answer);
 document.querySelector('#status').textContent="Host APIs checked";
 __adobe_cep__.evalScript(CHECK,function(answer){
    document.querySelector('#status').textContent=answer;
 });
});
</script>"""
file = root / "interfaces.txt"
(folder/"diagnostic.html").write_text(html.replace("PROBE",json.dumps(probe)).replace("DEST",json.dumps(str(file))).replace("CHECK",json.dumps(check)),encoding="utf-8")
before = unsigned("1")
bae=None
try:
    bae=Bae(str(exe), str(root), home=str(home))
    assert until(bae.endpoint, 90, "endpoint")
    bae.prepared()
    bae.front()
    mouse=Mouse(bae,"")
    mouse.menu("Window","Extensions","Cover diagnostic")
    assert until(file.is_file,50,"interfaces")
    print(file.read_text(encoding="utf-8"))
    def log():
        return (root / "bae.txt").read_text(encoding="utf-8",errors="replace")
    found=until(lambda:any(all(q in s for q in ["org.bae.cover.diagnostic","first access error","optionalFeature","last before alert","startPanel","probeMissing","settings","undefined"]) for s in log().splitlines()),12,None)
    time.sleep(2)
    bae.shot("caught")
    press("Enter")
    time.sleep(2)
    bae.shot("returned")
    print("error identified",bool(found))
    assert found
    assert not any(token in log() for token in ("private-value", "anotherProbe", "afterAlert"))
finally:
    if bae:
        bae.process.kill()
        bae.process.wait()
        bae.log.close()
    unsigned(before)
