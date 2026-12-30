"""Run generated files with BAE's production script host on a disposable desktop."""
from pathlib import Path
import json, os, subprocess, sys, tempfile, time, urllib.request

exe=Path(sys.argv[1]).resolve()
w=sys.platform=="win32"
with tempfile.TemporaryDirectory() as folder:
    home=Path(folder)
    root=home/"中文 空格 (1)"
    root.mkdir()
    if w:
        (root/"run.bat").write_bytes(b'@echo off\r\nping -n 2 127.0.0.1 >nul\r\necho ok>"%~dp0run.bat.done"\r\n')
        (root/"run.vbs").write_bytes(b'WScript.Sleep 500\r\nSet fs = CreateObject("Scripting.FileSystemObject")\r\nSet f = fs.CreateTextFile(WScript.ScriptFullName & ".done")\r\nf.WriteLine "ok"\r\nf.Close\r\n')
        (root/"run.rs").write_text('fn main(){std::thread::sleep(std::time::Duration::from_millis(500));std::fs::write(std::env::current_exe().unwrap().with_file_name("run.exe.done"),"ok").unwrap();}')
        subprocess.run(["rustc","run.rs","-o","run.exe"],cwd=root,check=True)
    else:
        (root/"run.command").write_text('#!/bin/sh\nsleep 0.5\nprintf ok > "$0.done"\n')
        (root/"run.command").chmod(0o755)
    (home/"config").mkdir()
    prefs={"scripting_expressions.allow_scripts_to_write_files":True,"startup_repair.enable_home_screen":False}
    (home/"config"/"preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":prefs}))
    env=dict(os.environ,HOME=folder,BAE_HOME=folder)
    proc=subprocess.Popen([str(exe),"--log","info"],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.STDOUT)
    try:
        for tick in range(600):
            endpoint=next(home.rglob("mcp-endpoint.json"),None)
            if endpoint and endpoint.stat().st_size>0:
                break
            assert proc.poll() is None
            time.sleep(.15)
        assert endpoint
        time.sleep(2)
        at=json.loads(endpoint.read_text())
        assert at["pid"]==proc.pid
        session={}
        def ask(method,params,**number):
            data=json.dumps({"jsonrpc":"2.0","method":method,"params":params,**number}).encode()
            head={"Authorization":"Bearer "+at["token"],"Content-Type":"application/json","Accept":"application/json, text/event-stream",**session}
            with urllib.request.urlopen(urllib.request.Request(at["url"],data,head),timeout=45) as answer:
                if answer.headers.get("Mcp-Session-Id"):
                    session["Mcp-Session-Id"]=answer.headers["Mcp-Session-Id"]
                return answer.read().decode()
        ask("initialize",{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"exec-test","version":"1"}},id=1)
        ask("notifications/initialized",{})
        def script(source):
            return ask("tools/call",{"name":"script_run","arguments":{"source":source}},id=next(ids))
        ids=iter(range(2,20))
        for name in (["run.bat","run.exe","run.vbs"] if w else ["run.command"]):
            marker=root/(name+".done")
            start=time.monotonic()
            said=script("var x=new File("+json.dumps(str(root/name))+"); 'started='+x.execute()+' exists='+new File(x.fsName+'.done').exists")
            elapsed=time.monotonic()-start
            for _ in range(50):
                if marker.is_file():
                    break
                time.sleep(.1)
            print(name,"started=true" in said,"exists=false" in said,"return_ms",round(1000*elapsed),"completed",marker.is_file(),"elapsed_ms",round(1000*(time.monotonic()-start)),flush=True)
        if w:
            literal="中文 输入 (1).mp3"
            for enc,cp in [("",936),("GBK",936),("UTF-8",65001)]:
                batch=root/("验证 "+str(cp)+enc+".bat")
                done=batch.with_suffix(".out")
                code='@echo off\r\nchcp '+str(cp)+'\r\nset "SRC='+literal+'"\r\nset SRC>"%~dpn0.out"\r\n'
                source='var x=new File('+json.dumps(str(batch))+');'
                if enc:
                    source+='x.encoding='+json.dumps(enc)+';'
                source+='x.open("w");var enc=x.encoding;x.write('+json.dumps(code)+');x.close();system.callSystem('+json.dumps('cmd.exe /d /s /c ""'+str(batch)+'""')+');"enc="+enc;'
                said=script(source)
                data=batch.read_bytes()
                encoding="gbk" if cp==936 else "utf-8"
                print(enc or "default","CP1252" in said,"bom",data.startswith(b"\xef\xbb\xbf"),"exact_input",literal.encode(encoding) in data,"exact_output",done.is_file() and b"SRC="+literal.encode(encoding) in done.read_bytes().splitlines(),flush=True)
    finally:
        proc.kill()
        proc.wait(timeout=15)
