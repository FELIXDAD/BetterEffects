"""Use the actual native File > Close Project and observe the final archive."""
from pathlib import Path
from seal_ui import Desktop,wait
import sys,time,zipfile

exe,root = map(lambda t: Path(t).resolve(),sys.argv[1:])
path=root/'Film.bae'
initial=path.stat().st_size
assert initial>190000000
ui=Desktop(exe,root)
def disk():
    try:
        return path.stat().st_size
    except OSError:
        return 0
def changes(label):
    ui.js(f'app.project.items.addComp("{label}",320,180,1,1,25);1;')
    before=path.stat().st_mtime_ns
    ui.key('Ctrl+S')
    wait(lambda:path.exists() and path.stat().st_mtime_ns!=before, 'save to disk',150)
    print(label, disk(),flush=True)
try:
    ui.open()
    ui.key("Ctrl+O")
    ui.choose(path)
    time.sleep(8)
    ui.shot("opened")
    wait(lambda:ui.js('app.project.file ? String(app.project.file.name) : "";')=='Film.bae', 'correct project',100)
    changes('First')
    wait(lambda:0<disk()<initial*0.75,'shrink after first save',410)
    print('after cleanup',disk(),flush=True)
    time.sleep(2)
    changes('Second')
    time.sleep(3)
    before_close=disk()
    ui.shot("saved")
    start=time.monotonic()
    ui.menu("File","Close Project")
    wait(lambda:ui.js('app.project.file ? 1 : 0;')==0,'closed',45)
    print('closed',time.monotonic()-start,flush=True)
    ui.shot("closed")
    wait(lambda:0<disk()<initial*0.75,'closed file shrinks',410)
    time.sleep(3)
    with zipfile.ZipFile(path) as f:
        assert f.testzip() is None
    print('CLOSED initial',initial,'before_close',before_close,'final',disk(),'elapsed',time.monotonic()-start,flush=True)
    ui.read_project(path)
    names=ui.js('var a=[];for(var i=1;i<=app.project.numItems;i++)a.push(app.project.item(i).name);a.join(",");')
    print("reopened",names,flush=True)
    assert 'First' in names and 'Second' in names
    ui.shot('reopened')
finally:
    if ui.app:
        ui.shot('finish')
    ui.stop()
