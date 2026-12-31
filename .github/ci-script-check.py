"""Run a general plug-in in BAE. It requests scripts from entry and from an actual idle hook."""
from pathlib import Path
import os, shutil, sys, time
root = Path.cwd()
sys.path.insert(0,str(root/'tools/windows'))
from bae_window import start, until, click
from plugin_menus import says_what_it_is
from plugin_windows import Names
out=root/'results'/'scripts'
plugins=out/'plug-ins'
plugins.mkdir(parents=True)
plugin=plugins/'script_answers.aex'
shutil.copyfile(root/'target/debug/examples/script_answers.dll',plugin)
says_what_it_is(str(plugin))
kit=root/'measured/js'
os.environ.update(BAE_AEX_RUNNER=str(kit/'bae-aex-runner.exe'),BAE_AEX_ONLY_PLUGIN_PATH='1',BAE_AEX_PLUGIN_PATH=str(plugins),BAE_EXAMINER=str(out),BAE_AEX_TRACE='1')
bae=start(kit/'bae.exe',str(out))
try:
    labels=Names(bae.window)
    new=labels.find("New project") or labels.find("新建项目")
    if new: click(*new[1])
    bae.front()
    def replies():
        path=out/'answers.tsv'
        return path.read_text(encoding='utf-8').splitlines() if path.exists() else []
    until(lambda:any('next\tidle\t' in row for row in replies()),60,None)
    for row in replies(): print(row)
    for line in Path(bae.log.name).read_text(encoding='utf-8',errors='replace').splitlines():
        if 'AEGP_ExecuteScript' in line or 'script_answers' in line: print(line[:280])
    for when in ('start','idle'):
        for name,expected in [('literal','ready'),('integer','0'),('boolean','false'),('unicode','界面'),('empty',''),('null','null'),('void','undefined'),('next','ok')]:
            key=f'AEGP_ExecuteScript\t{name}\t{when}\t0\tresult={len(expected.encode())+1}:"{expected}"'
            assert sum(row.startswith(key) for row in replies())==1,key
        bad=f'AEGP_ExecuteScript\texception\t{when}\t0\tresult=1:""'
        assert sum(row.startswith(bad) and 'Uncaught JavaScript exception: test 42' in row for row in replies())==1,bad
finally:
    if bae.process.poll() is None: bae.process.kill()
    bae.process.wait(timeout=20)
    bae.log.close()
