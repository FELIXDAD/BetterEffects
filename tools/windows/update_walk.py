"""Disposable Windows runner only. Real BAE windows, our plug-ins and our local release server."""
import ctypes as C
import json, os, shutil, subprocess, sys, time, traceback
from pathlib import Path
import psutil
from bae_window import Bae, U, W, click, write, until
from press_keys import press
from update_itself import Box, Running, version_of, title_of
import plugin_menus as pm
from panel_checks import unsigned
import extension_pages
from use_mouse import Mouse
from releases_page import serve, publish, downloaded, Page

ROOT=Path.cwd()
REPORT=ROOT/"results"
PUBLISHED=ROOT/"official"
BUTTON="Restart and Update"
SAVE="Save changes"
CASES=["resident","scanning","hung","window","render","extension","second","protected","locked","unsaved"]
settings={"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False}
def wait(read,seconds,why):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        found=read()
        if found: return found
        time.sleep(.2)
    raise AssertionError(why)
def children(b):
    def name(p):
        try:return p.name().lower()
        except psutil.Error:return ""
    return {p.pid:name(p) for p in psutil.Process(b.process.pid).children(recursive=True) if name(p)}
def runners(b):
    return [pid for pid,name in children(b).items() if name=="bae-aex-runner.exe"]
def alive(pids):
    return [pid for pid in pids if psutil.pid_exists(pid)]
def click_item(box, text):
    buttons=[r for n,*r in box.panels.read() if n==text and r[2]>r[0]]
    assert buttons, text
    l,t,r,bot=max(buttons,key=lambda b:b[1])
    U.SetCursorPos(l+10,t-10)
    time.sleep(.08)
    click((l+r)//2,(t+bot)//2)
    return time.monotonic()
def summary(box):
    return [n for n,*_ in box.panels.read() if any(k in n.lower() for k in ("update","version","saving","rendering","another bae","may not","plug-in’s","open and uses","save changes","try again","running","something went","failed","error"))][-20:]
def only(text, path):
    return text in path.read_text(errors="replace") if path.exists() else False
def marker(box):
    return box.has(BUTTON,"may not change","Try Again","could not","cannot be updated")
def prepared(b):
    wait(b.endpoint,90,"no endpoint")
    b.front()
    time.sleep(2)
    return Mouse(b,""),Box(b)
def create(home,kind,plugins,log):
    (home/"config").mkdir(parents=True)
    env=dict(BAE_AEX_PLUGIN_PATH=str(plugins),BAE_AEX_ONLY_PLUGIN_PATH="1",BAE_TEST_STAYS=str(log))
    plugins.mkdir()
    if kind in ["resident","hung","window"]:
        for i in range(4 if kind=="resident" else 1):
            p=plugins/f"Stays{i}.aex"
            shutil.copyfile("stays.dll",p)
            pm.COMMAND=f"BAE Stays {i}" if kind=="resident" else "BAE Stays"
            pm.says_what_it_is(str(p))
        if kind=="window":env["BAE_TEST_STAYS_COMMAND"]="1"
    if kind=="scanning":
        env.update(BAE_OPENS_WINDOWS_LOG=str(log),BAE_OPENS_WINDOWS_ASKS=str(home/"no-form"))
        for i in range(100):
            shutil.copyfile("opens_windows.dll", plugins/f"Read{i:03}.aex")
    if kind=="extension":
        extension_pages.INFO=extension_pages.INFO.replace("</Resources>", "<CEFCommandLine><Parameter>--enable-nodejs</Parameter></CEFCommandLine></Resources>")
        page="""<!doctype html><body style="background:#236">
        <pre id="result" style="color:white">Update test</pre><script>
        var p=require('child_process').spawn("node.exe",["-e","setTimeout(function(){{}},150000)"]);
        document.getElementById("result").textContent="node "+p.pid;
        cep.fs.writeFile({file},"node "+p.pid);</script></body>"""
        extension_pages.make(str(home),{"green":(0,255,0)},page,260)
    return env
def restricted(folder,deny):
    # The runner has admin rights. Deny only its own test subdirectory creation, then restore.
    me=subprocess.check_output(["whoami"],text=True).strip()
    if deny: subprocess.run(["icacls",str(folder),"/deny",me+":(WD,AD)"],check=True)
    else: subprocess.run(["icacls",str(folder),"/remove:d",me],check=True)
def take_lock(folder):
    script=r"""
import ctypes as c,sys,time
from ctypes import wintypes as w
k=c.WinDLL("kernel32",use_last_error=True)
open_file=k.CreateFileW
open_file.restype=w.HANDLE
open_file.argtypes=[w.LPCWSTR,w.DWORD,w.DWORD,w.LPVOID,w.DWORD,w.DWORD,w.HANDLE]
handle=open_file(sys.argv[1],0x80000000,1,None,3,0,None)
assert handle not in (0,-1,c.c_void_p(-1).value),c.get_last_error()
print("held",flush=True)
input()
time.sleep(3)
k.CloseHandle(w.HANDLE(handle))
print("released",flush=True)
"""
    p=subprocess.Popen([sys.executable,"-u","-c",script,str(folder/"bae-aex-runner.exe")],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
    assert p.stdout.readline().strip()=="held"
    return p
def run(case,row):
    suffix,kind=case.split("-",1)
    own=REPORT/case
    own.mkdir(parents=True)
    home=own/"home"
    folder=own/"BAE" if kind!="protected" else Path(os.environ["ProgramFiles"])/("BAE update test "+os.environ["GITHUB_RUN_ID"])
    shutil.copytree("old"+suffix,folder)
    project=own/"UpdateCheck.bae"
    log=own/"fixture.txt"
    exe=str(folder/"bae.exe")
    plugin_env=create(home,kind,own/"Plugins",log)
    old_env=os.environ.copy()
    row["source"]="0.2."+suffix
    assert row["source"]==version_of(exe)
    processes=[]
    protected=False
    b=None
    before=unsigned("1") if kind=="extension" else None
    Page.asked.clear()
    try:
        if kind=="protected":
            restricted(folder,True)
            protected=True
            try: (folder/"denied-test").mkdir()
            except PermissionError: row["permission_check"]="denied"
            else:raise AssertionError("runner can still write")
        os.environ.update(plugin_env)
        b=Bae(exe,str(own),settings,"info,bae_update=debug",str(home))
        processes.append(b.process)
        d,box=prepared(b)
        scene='var c=app.project.items.addComp("UpdateScene",640,360,1,20,25); var l=c.layers.addSolid([1,0,0],"UpdateLayer",100,100,1);l.rotation.setValueAtTime(0,0);l.rotation.setValueAtTime(20,360);c.openInViewer();'
        if kind=="render":
            scene=scene.replace("1,20,25","1,1,25")
            scene+='var q=app.project.renderQueue.items.add(c);q.outputModule(1).file=new File('+json.dumps((own/"Rendered.mp4").as_posix())+');'
        if kind!="unsaved":scene+='app.project.save(new File('+json.dumps(project.as_posix())+'));'
        got=d.script(scene+'"created";')
        assert "created" in got,got[:400]
        if kind!="unsaved":wait(lambda:project.is_file() and project.name in title_of(b.window),45,"did not save")
        time.sleep(1)
        if not marker(box):
            assert box.menu("Help","Check for Updates")
        wait(lambda:marker(box),135,"no update offered: "+str(summary(box)))
        if protected:
            row["denied_message"]=summary(box)
            b.shot("protected")
            restricted(folder,False)
            protected=False
            if box.has("Try Again"):click_item(box,"Try Again")
            else:
                if box.has("OK"):click_item(box,"OK")
                box.menu("Help","Check for Updates")
        wait(lambda:box.has(BUTTON),120,"did not become ready")
        time.sleep(2)
        b.shot("ready")
        row["from"]=title_of(b.window)
        if suffix=="13":assert "0.2.13" in row["from"],row
        row["downloads"]=downloaded()
        other=None
        lock=None
        if kind=="window":
            wait(lambda:pm.in_the_menus(b.window),50,"no window plug-in menu command")
            d.menu("Window","BAE Stays")
            wait(lambda:pm.windows_called("BaeTestStays"),25,"no plug-in window")
            b.shot("plugin")
            b.front()
        if kind=="extension":
            d.menu("Window","Extensions","Cover green")
            wait(lambda:"node.exe" in children(b).values(),40,"node is not running")
            assert "msedgewebview2.exe" in children(b).values()
            b.shot("webview")
            b.front()
        if kind=="second":
            sec=own/"other"
            sec.mkdir()
            other=Bae(exe,str(sec),settings)
            processes.append(other.process)
            wait(other.endpoint,90,"no second endpoint")
            b.front()
            wait(lambda:box.has("another BAE","Another BAE"),25,"second window not named")
        if kind=="render":
            if not d.rects("^Render$"):
                press("Ctrl+Alt+0")
                d.settle()
            d.hand.click(d.middle("^Render$"))
            wait(lambda:box.has("BAE is rendering"),30,"no render in progress")
        if kind in ["second","render"]:
            row["busy"]=summary(box)
            b.shot("busy")
            click_item(box,BUTTON)
            time.sleep(1)
            assert b.process.poll() is None
            if other:
                other.front()
                press("Alt+F4")
                other.process.wait(timeout=45)
                b.front()
            wait(lambda:not box.has("BAE is rendering","another BAE","Another BAE","BAE is saving"),330,"still blocked")
            time.sleep(8)
            row["auto_restart_after_export"]=b.process.poll() is not None
            b.shot("released")
            if kind=="render":
                import imageio_ffmpeg
                files=list(own.rglob("Rendered*.mp4"))
                row["file_bytes"]=max([p.stat().st_size for p in files] or [0])
                assert row["file_bytes"]>0, [str(p) for p in own.glob("*")]
                row["frames"],row["seconds"]=imageio_ffmpeg.count_frames_and_secs(str(files[0]))
                assert row["frames"]==25,row["frames"]
                assert b.process.poll() is None and box.has(BUTTON)
                row["second_click"]=True
        if kind=="hung":
            log.with_suffix(".hold").touch()
            wait(lambda:only("hung ",log),18,"no hung plug-in")
            log.with_suffix(".hold").unlink()
        if kind in ("scanning","resident","hung","window"):
            row["runners"]=runners(b)
            row["fixture"]=log.read_text(errors="replace").splitlines()[-5:] if log.exists() else []
            print("SETUP",kind,row,flush=True)
            assert len(row["runners"])>=(4 if kind=="resident" else 1),row
            if kind=="scanning":assert any(only("starts "+str(pid),log) for pid in row["runners"])
        row["children"]=children(b)
        if kind=="extension":
            node=next(psutil.Process(pid) for pid,name in row["children"].items() if name=="node.exe")
            row["node_executable"]=node.exe()
            assert not Path(node.exe()).is_relative_to(folder)
            row["node_parent"]=node.ppid()
            row["node_started"]=node.create_time()
        row["message"]=summary(box)
        b.shot("click")
        if kind=="locked":
            lock=take_lock(folder)
            processes.append(lock)
        now=click_item(box,BUTTON)
        if kind in ("scanning","hung","resident","window"):row["at_click"]=alive(row["runners"])
        if lock:
            lock.stdin.write("\n")
            lock.stdin.flush()
        if kind=="unsaved":
            wait(lambda:box.has(SAVE,"Save Changes","Don't Save") or b.dialog(),35,"unsaved project not asked about")
            b.shot("asked")
            row["asked"]=summary(box)
            if not b.dialog():click_item(box,"Save")
            wait(b.dialog,30,"no Save As")
            time.sleep(2)
            write(str(project))
            time.sleep(.5)
            press("Enter")
            wait(project.is_file,60,"unsaved project not written")
        if lock:
            assert lock.stdout.readline().strip()=="released"
            row["lock_s"]=round(time.monotonic()-now,3)
        old=b.process.pid
        b.process.wait(timeout=85)
        row["ended_s"]=round(time.monotonic()-now,3)
        row["after_exit"]=alive(row["children"])
        fresh=Running(exe,b,old)
        row["new_s"]=round(time.monotonic()-now,3)
        row["old_children_left"]=alive(row["children"])
        row["version"]=version_of(exe)
        fresh.front()
        time.sleep(4)
        fresh.shot("reopened")
        row["message_after"]=summary(Box(fresh))
        row["title"]=title_of(fresh.window)
        print("RETURNED",kind,row,flush=True)
        assert row["version"]=="0.2.14",row["message_after"]
        wait(lambda:project.name in title_of(fresh.window),75,"did not reopen the project")
        class Pid:
            pid=fresh.pid
        fresh.process=Pid()
        wait(fresh.endpoint,60,"no endpoint in new version")
        names=fresh.tool("script_run",source='var o=[];for(var i=1;i<=app.project.numItems;i++)o.push(app.project.item(i).name);o.join("|");')
        row["scene"]=names[:280]
        assert "UpdateScene" in names or any("UpdateScene" in x for x in fresh.comps()),names
        fresh.shot("project")
        row["old_children_left"]=alive(row["children"])
        assert not any(row["children"][p] in ("bae-aex-runner.exe","msedgewebview2.exe") for p in row["old_children_left"]),row["old_children_left"]
        new_pid=psutil.Process(fresh.pid)
        new_plugins=lambda:[p.pid for p in psutil.process_iter(["exe"]) if p.info["exe"] and Path(p.info["exe"])==folder/"bae-aex-runner.exe"]
        row["new_runners"]=new_plugins()
        box2=Box(fresh)
        if box2.has("OK"):click_item(box2,"OK")
        if kind=="hung":
            with log.open("a") as f:f.write("new host\n")
            log.with_suffix(".hold").touch()
            wait(lambda:any(only("hung "+str(pid),log) for pid in new_plugins()),25,"fresh plugin not hung")
            log.with_suffix(".hold").unlink()
        if kind=="window":
            wait(lambda:pm.in_the_menus(fresh.window),45,"no reopened command")
            Mouse(fresh,"").menu("Window","BAE Stays")
            wait(lambda:pm.windows_called("BaeTestStays"),25,"no reopened plugin window")
            fresh.front()
        time.sleep(1)
        fresh.shot("closing")
        row["closing_runners"]=new_plugins()
        press("Alt+F4")
        time.sleep(2)
        if U.IsWindow(fresh.window) and box2.has("Don't Save"):click_item(box2,"Don't Save")
        new_pid.wait(timeout=55)
        row["runners_after_close"]=new_plugins()
        time.sleep(12)
        row["remaining"]=new_plugins()
        assert not row["remaining"],row["remaining"]
        if kind=="extension":
            try: node.wait(timeout=175)
            except psutil.NoSuchProcess: pass
            row["node_natural_lifetime_s"]=round(time.time()-row["node_started"],1)
            row["children_after_timeout"]=alive(row["children"])
            assert not row["children_after_timeout"]
        row["ok"]=True
    finally:
        if b and b.process.poll() is None:
            b.shot("last")
            try: row["last_message"]=summary(Box(b))
            except Exception:pass
        if protected:restricted(folder,False)
        if kind=="extension":unsigned(before)
        os.environ.clear()
        os.environ.update(old_env)
        for p in processes:
            if p.poll() is None:p.kill()
        for p in psutil.process_iter(["exe"]):
            if p.info["exe"] and Path(p.info["exe"]).is_relative_to(folder):
                try:p.kill()
                except psutil.Error:pass
        time.sleep(2)
REPORT.mkdir(exist_ok=True)
serve()
publish(str(next((ROOT/"p14").glob("BAE-0.2.14-x86_64-windows.zip"))))
report={}
all_cases=["13-"+c for c in CASES]+[v+"-"+c for v in ("11","12") for c in ("resident","hung")]
for case in sys.argv[1:] or all_cases:
    report[case]=row={"ok":False}
    try:run(case,row)
    except Exception as e:
        row["error"]=str(e)[:500]
        traceback.print_exc()
    print("CASE",case,json.dumps(row,ensure_ascii=False),flush=True)
    (REPORT/"matrix.json").write_text(json.dumps(report,indent=2,ensure_ascii=False),encoding="utf-8")
sys.exit(int(not all(r["ok"] for r in report.values())))
