"""Synthetic imported settings, one process and isolated home per case."""
from pathlib import Path
import os,json,time,subprocess,sys,signal,fcntl,tempfile

exe=Path(sys.argv[1]).resolve()
gui=exe.name=='bae'
root=Path(tempfile.mkdtemp())
path=str(root/"absent"/"cache")
bad=root/"missing.aep"
slow=root/"delayed.aep"
slow.write_bytes(b"synthetic unreadable template")
template={"project.new_project_loads_template":True,"project.project_template":str(slow)}
cases={
"default":{},
"cache_missing":{"disk.disk_cache_folder":path},
"cache_new":{"disk.disk_cache_folder":str(root/"empty")},
"cache_file":{"disk.disk_cache_folder":str(slow)},
"cache_min":{"disk.max_disk_cache_size_gb":0},
"cache_max":{"disk.max_disk_cache_size_gb":1024},
"media_db":{"disk.media_cache_database_folder":path},
"media_cache":{"disk.media_cache_folder":path},
"auto_save":{"project.auto_save_location_mode":"custom_location","project.auto_save_folder":path},
"auto_time":{"project.auto_save_interval_minutes":1440},
"undo_min":{"general.levels_of_undo":1},
"undo_max":{"general.levels_of_undo":100000},
"grid_black":{"grids_guides.grid_color":"#000000"},
"transparency_white":{"grids_guides.transparency_grid_color_1":"#ffffff"},
"theme_light":{"appearance.color_theme":"light"},
"template_missing":dict(template,**{"project.project_template":str(bad)}),
"template_readable":template,
"template_locked":template,
}
(root/"empty").mkdir()
caught=[]
signal.signal(signal.SIGIO,lambda *a:caught.append('open'))
for name,settings in cases.items():
    folder=root/name
    (folder/"config").mkdir(parents=True)
    (folder/"config"/"preferences.json").write_text(json.dumps({"kind":"bae-preferences","version":1,"data":settings}))
    env=dict(os.environ,BAE_HOME=str(folder),HOME=str(folder),RUST_BACKTRACE="1")
    log=Path("result")/(name+".log")
    locked=name=="template_locked"
    if locked:
        f=slow.open('r+b')
        fcntl.fcntl(f,fcntl.F_SETLEASE,fcntl.F_WRLCK)
    start=time.monotonic()
    with log.open("w") as out:
        p=subprocess.Popen([str(exe)],env=env,stdout=out,stderr=subprocess.STDOUT,start_new_session=True)
        try:
            status=p.wait(timeout=(20 if gui else 4) if locked else (45 if gui else 10))
        except subprocess.TimeoutExpired:
            status="TIMEOUT"
        finally:
            if locked:
                fcntl.fcntl(f,fcntl.F_SETLEASE,fcntl.F_UNLCK)
                f.close()
            try: os.killpg(p.pid,signal.SIGKILL)
            except ProcessLookupError: pass
            p.wait()
    phases=[l for l in log.read_text(errors='replace').splitlines() if l.startswith('PHASE')]
    print(name,status,round(time.monotonic()-start,3),[line[:128] for line in phases[-3:]],caught,flush=True)
    if name=="default" and status!=0:
        print(log.read_text(errors='replace')[-1100:])
        sys.exit(2)
    if status!=0 or not phases or phases[-1]!="PHASE ready":
        with open('result/fail.txt','a') as out: print(name,status,file=out)
