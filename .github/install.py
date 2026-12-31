"""Install the vendor's official free plug-in using its custom-directory UI on a disposable runner."""
from pathlib import Path
import os,sys,time
assert sys.platform=='win32' and os.environ.get('GITHUB_ACTIONS')=='true'
from pywinauto import Application
from pywinauto.controls.uia_controls import EditWrapper
exe, target = map(lambda x:Path(x).resolve(),sys.argv[1:])
assert target.is_relative_to(Path(os.environ['RUNNER_TEMP']).resolve())
assert target.is_dir() and not list(target.iterdir())
app=Application(backend='uia').start('"'+str(exe)+'"',timeout=30)
def label(c):
    return c.window_text().replace('&','').strip().strip('><. ').lower()
def snapshot():
    controls=[]
    for win in app.windows():
        controls.append(win)
        controls.extend(win.descendants())
    return [c for c in controls if c.is_visible()]
def go(c):
    print("action",label(c)[:60],flush=True)
    c.click_input()
    time.sleep(1.0)
try:
    set_path=False
    seen=set()
    for _ in range(24):
        if list(target.rglob('Saber.aex')):
            time.sleep(2)
            break
        time.sleep(0.75)
        elements=snapshot()
        buttons=[c for c in elements if c.element_info.control_type in ('Button','RadioButton','CheckBox') and c.is_enabled()]
        print('controls',[(c.element_info.control_type,label(c)[:60]) for c in buttons],flush=True)
        restricted=('license','licence','agreement','terms of','eula','accept','agree','authoriz','sign in','log in','login','password','serial number','activate','register','registration','activation')
        if any(word in label(c) for c in elements for word in restricted):
            raise SystemExit('STOP: agreement, login or authorization requires operator review')
        def choose(*names):
            return next((c for c in buttons if label(c) in names),None)
        path=next((c for c in elements if c.element_info.control_type=='Edit' and c.is_enabled()),None)
        if path and not set_path and ('custom' in seen or 'browse' in seen):
            EditWrapper(path.element_info).set_edit_text(str(target))
            if str(target).lower() not in path.get_value().lower(): raise SystemExit('Path verification failed')
            set_path=True
            confirm=choose('ok','select folder','choose','open')
            if confirm: go(confirm)
            continue
        custom=next((c for c in buttons if 'custom' in label(c)),None)
        if custom and 'custom' not in seen:
            seen.add('custom')
            go(custom)
            continue
        browse=choose('browse','choose folder','select folder')
        if browse and not set_path and 'browse' not in seen:
            seen.add('browse')
            go(browse)
            continue
        install=choose('install','install now')
        if install:
            if not set_path: raise SystemExit('No verified custom path')
            if 'install' not in seen:
                seen.add('install')
                go(install)
            continue
        nxt=choose('next','continue')
        if nxt: go(nxt)
    assert len(list(target.rglob('Saber.aex')))==1, 'No installed Saber in isolated directory'
finally:
    if app.is_process_running():
        app.kill()
