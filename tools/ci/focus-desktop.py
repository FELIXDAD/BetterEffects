"""Only on a disposable Windows runner. Read text and selection through AccessKit."""
import json, os, re, sys, time, traceback
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS') == 'true' and sys.platform == 'win32'
sys.path.insert(0,str(Path("tools/windows").resolve()))
from seal_ui import Desktop, mid
from seal_dialogs import click_menu
from bae_window import write
folder=Path('focus-proof').resolve()
w=Desktop(Path(os.environ["RUNNER_TEMP"])/'market-pair'/'narrow'/'bae.exe',folder)
summary=[]
def select(pattern, kind=None):
    panels=w.d.panels
    def matching():
        root=panels.a.ElementFromHandle(panels.window)
        elements=root.FindAllBuildCache(4,panels.a.CreateTrueCondition(),panels.request)
        choices=[]
        for i in range(elements.Length):
            e=elements.GetElement(i)
            r=e.CachedBoundingRectangle
            if re.search(pattern,e.CachedName or '') and r.right>r.left and r.bottom>r.top:
                choices.append((e.CachedControlType,e.CachedName,(r.left,r.top,r.right,r.bottom)))
        return choices
    for _ in range(10):
        choices=matching()
        options=[(t,n,r) for t,n,r in choices if kind is None or t in kind]
        if options:break
        time.sleep(.45)
    print("Choices",pattern,choices,flush=True)
    if not options:
        print("UI controls", [x[0] for x in w.rows()][-68:],flush=True)
        raise AssertionError(pattern)
    t,n,rect=options[-1]
    w.click(mid(rect))
    time.sleep(.65)

def read():
    from comtypes.gen import UIAutomationClient as A
    a=w.d.panels.a
    x=a.GetFocusedElement()
    if x.CurrentProcessId!=w.app.process.pid:
        return {'focus':'outside'}
    d={'focus':x.CurrentName,'role':x.CurrentControlType}
    try:
        text=x.GetCurrentPattern(10014).QueryInterface(A.IUIAutomationTextPattern)
        d["full"]=text.DocumentRange.GetText(-1)
        selection=text.GetSelection()
        d["selected"]=selection.GetElement(0).GetText(-1) if selection.Length>0 else ''
    except Exception as error:
        d["error"]=str(error)[:150]
    if not d.get('full'):
        try:
            d['full']=x.GetCurrentPattern(10002).QueryInterface(A.IUIAutomationValuePattern).CurrentValue
        except Exception as error:
            d['valueError']=str(error)[:150]
    return d

def visit(title,open_it,fields):
    try:
        open_it()
        time.sleep(1.3)
        w.shot(title+"-before")
        for field,pattern,typed in fields:
            step={'window':title,'field':field}
            try:
                select(pattern,(50004,50016))
                w.shot(title+"-"+field)
                step['before']=before=read()
                write(typed)
                time.sleep(1.1)
                step['after']=after=read()
                w.shot(title+"-"+field+"-typed")
                step['ok']=bool(before.get('full') and before.get('full')!=typed and after.get('full')==typed and ('selected' not in before or before['selected']==before['full']))
            except Exception:
                step.update(ok=False,exception=traceback.format_exc()[-500:])
            summary.append(step)
            print(json.dumps(step,ensure_ascii=False),flush=True)
    except Exception:
        traceback.print_exc()
        summary.append({'window':title,'ok':False})
        w.shot(title+"-stopped")
    finally:
        w.key("Esc")
        time.sleep(.7)
        if w.find(r"^Cancel$"):w.key("Esc")
        time.sleep(.6)
        (folder/'selection.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding='utf-8')
try:
    w.scene('l.selected=true;')
    w.rows()
    visit('composition',lambda:w.key('Ctrl+K'),[('fps','^Frame Rate$','42'),('start','^Start Timecode$','13'),('duration','^Duration$','17')])
    def layer():
        w.tap(r"Layer \d+ .*Red”$")
        w.key('Ctrl+Shift+Y')
        time.sleep(1)
        select('^Width:?$', (50004,50016))
    visit('solid',layer,[('name','^Name$','LayerX')])
    def render():
        click_menu(w,"Composition/Add to Render Queue")
        w.tap(' · Render Settings$')
    visit('render',render,[('fps','^Use this frame rate:$','37')])
    visit('preferences',lambda:click_menu(w,'Edit/Preferences/Grids  Guides...'),[('grid','^Gridline Every:?$','57')])
    step={'window':'properties','field':'opacity'}
    try:
        # A tab immediately after typing commits the model. Escape leaves the next editor.
        query='app.project.activeItem.layer(1).property("ADBE Transform Group").property("ADBE Opacity").value;'
        step['initial']=str(w.js(query))
        select('Opacity$', (50016,))
        step['before']=read()
        write("37")
        w.key("Tab")
        time.sleep(1)
        w.shot("opacity-tab")
        step['tab']=str(w.js(query))
        w.key("Esc")
        w.key("Ctrl+Z")
        time.sleep(1)
        step['undo']=str(w.js(query))
        w.shot("opacity-undo")
        step['ok']=(float(step['initial'])==float(step['undo'])==100 and float(step['tab'])==37)
    except Exception:
        step.update(ok=False,exception=traceback.format_exc()[-570:])
        w.shot("opacity-failed")
        w.key("Esc")
    print(step,flush=True)
    summary.append(step)
    (folder/'selection.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding='utf-8')
finally:
    w.key("Esc")
    time.sleep(.6)
    w.stop(graceful=True)
print(summary)
assert len(summary)==7 and all(step['ok'] for step in summary)
