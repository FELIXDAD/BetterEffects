import json, os, shutil, subprocess, sys
from pathlib import Path
w = sys.platform == "win32"
root = Path(os.environ["AUDIO_PROBE"])
root.mkdir(parents=True,exist_ok=True)
def quoted(p):
    return '"' + str(p) + '"'
src = root / '中文 输入 (1).mp3'
exe = root / ("ffmpeg.exe" if w else "ffmpeg")
if len(sys.argv)>1:
    report = root / "report.json"
    print(json.dumps(json.loads(report.read_text(encoding="utf-8")), ensure_ascii=False, indent=2).replace(str(root).replace(chr(92),chr(92)*2),"WORK"))
    for name in ("default","utf8","gbk"):
        bat = root / f"试验 (x)-{name}.bat"
        if not bat.exists():
            print("BATCH",name,"absent")
            continue
        data=bat.read_bytes()
        print("BATCH",name,"bytes",len(data),"prefix",data[:18].hex(),"utf8", "中文 输入 (1).mp3".encode() in data, "gbk", "中文 输入 (1).mp3".encode("gbk") in data, "matched",(root/(name+".done")).is_file())
    for name in ("redirect","merged"):
        log=root/(name+".log")
        print("LOG",name,log.stat().st_size if log.exists() else None)
    for name in ["run.bat","run.exe","run.vbs"] if w else ["run.command"]:
        print("EXECUTE",name,(root / (name+".done")).is_file())
    for line in (root/"cases.json").read_text(encoding="utf-8").splitlines():
        name=json.loads(line)["name"]
        if name in ("cwd","timing","path","lookup","raw","codepage"): continue
        p = root / (name+".wav")
        if p.is_file():
            import wave
            try:
                with wave.open(str(p),"rb") as wav:
                    seconds = wav.getnframes()/wav.getframerate()
                print("WAV",p.name,p.stat().st_size,seconds,"expected_duration",0.74 < seconds < 0.87)
            except Exception as error:
                print("INVALID",p.name,str(error))
        else:
            print("NO WAV",p.name)
    sys.exit(0)
original=shutil.which("ffmpeg")
if w and "ChocolateyInstall" in os.environ:
    # Copy the actual executable rather than the package manager's shim.
    installed=Path(os.environ["ChocolateyInstall"])/"lib"/"ffmpeg"
    original=next(installed.rglob("ffmpeg.exe"),original)
if not original:
    raise RuntimeError("ffmpeg missing from test runner")
shutil.copy2(original,exe)
subprocess.run([str(exe),"-hide_banner","-loglevel","error","-f","lavfi","-i","anullsrc=r=44100:cl=mono","-t","1",str(src)],check=True)
probe=root/"timing.rs"
probe.write_text('''use std::{io::Read,time::{Duration,Instant}};
fn main() {
 let dir=std::env::current_exe().unwrap().parent().unwrap().to_owned();
 if std::env::args().count()==1{
    std::thread::sleep(Duration::from_millis(500));
    std::fs::write(dir.join("run.exe.done"),"ok").unwrap();
    return;
 }
 let begin=Instant::now();
 let (tx,rx)=std::sync::mpsc::channel();
 std::thread::spawn(move || {let _=tx.send(std::io::stdin().read(&mut [0u8;1]));});
 println!("stdin={:?} elapsed={:?}",rx.recv_timeout(Duration::from_secs(2)),begin.elapsed());
 println!("working_directory_is_parent={} inherits_path={}",std::env::current_dir().unwrap()==dir.parent().unwrap(),std::env::var_os("PATH").is_some());
 eprintln!("diagnostic");
 std::thread::sleep(Duration::from_millis(350));
 std::fs::write(dir.join("wait.done"),"ok").unwrap();
 std::process::exit(5);
}''',encoding="utf-8")
helper=root/"run.exe"
subprocess.run(["rustc",str(probe),"-o",str(helper)],check=True)
if w:
    (root/"run.bat").write_bytes(b'@echo off\r\nping -n 2 127.0.0.1 >nul\r\necho done>"%~dp0run.bat.done"\r\n')
    (root/"run.vbs").write_bytes(b'WScript.Sleep 500\r\nSet fs = CreateObject("Scripting.FileSystemObject")\r\nSet f = fs.CreateTextFile(WScript.ScriptFullName & ".done")\r\nf.WriteLine "ok"\r\nf.Close\r\n')
else:
    (root/"run.command").write_text('#!/bin/sh\nsleep 0.5\nprintf ok > "$0.done"\n')
    (root/"run.command").chmod(0o755)
cmds={}
for k in ["direct","nested","single","redirect","merged","chain","pipe","escaped","wrapped"] :
    out = root/(k+".wav")
    line = f'{quoted(exe)} -hide_banner -loglevel error -i {quoted(src)} -filter:a "atempo=1.25" {quoted(out)}'
    log = quoted(root/(k+".log"))
    if k=="nested": line='cmd.exe /c "'+line+'"' if w else "/bin/sh -c '"+line+"'"
    if k=="wrapped": line='"'+line+'"'
    if k=="single": line=line.replace('"',"'")
    if k=="redirect": line+=' && echo redirected > '+log
    if k=="merged": line=line.replace("-loglevel error","-loglevel info")+' > '+log+' 2>&1'
    if k=="chain": line+=' && echo done'
    if k=="pipe": line=line.replace("-loglevel error","-loglevel info")+' 2>&1 | '+('findstr /v NUL' if w else 'cat')
    if k=="escaped": line+=' && echo a^&b' if w else ' && echo a\\&b'
    cmds[k]=line
cmds["timing"]=quoted(helper)+" --read"
cmds["lookup"]="where.exe ffmpeg" if w else "command -v ffmpeg"
cmds["codepage"]="chcp" if w else "locale charmap"
cmds["raw"]="echo 中文语音"
cmds["cwd"]="cd" if w else "pwd"
cmds["path"]="where.exe cmd.exe" if w else "command -v sh"
(root/"cases.json").write_text("".join(json.dumps({"name":key,"command":cmd},ensure_ascii=False)+"\n" for key,cmd in cmds.items()),encoding="utf-8")
