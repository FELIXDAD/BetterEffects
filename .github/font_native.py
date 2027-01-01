from pathlib import Path
import sys, time, os, subprocess
sys.path.insert(0,str(Path('tools/windows').resolve()))
from bae_window import Bae, U
from change_scale import scale
from PIL import ImageGrab

exe=Path('target/debug/bae.exe').resolve()
assert exe.exists() and os.environ['GITHUB_ACTIONS']=='true'
os.environ.update(BAE_LANG='zh',BAE_GPU_BACKEND='dx12',BAE_GPU_ADAPTER='software',BAE_GPU_VALIDATION='0')
attributes={'appearance.language':'zh-CN','appearance.color_theme':'darkest',
 'updates.check_automatically':False, 'updates.install_automatically':False,
 'startup_repair.enable_home_screen':False,'previews.cache_frames_when_idle':False}
shots=Path('proof')
shots.mkdir(exist_ok=True)
original=scale()
try:
 for pct in [100,150]:
  if scale()!=pct:
   scale(pct)
   time.sleep(4)
  assert scale()==pct
  for phase in ['before','after']:
   name=f'{pct}-{phase}'
   work=Path(os.environ['RUNNER_TEMP'])/('title-'+name)
   work.mkdir()
   dialog=work/'show-dialog'
   os.environ.update(BAE_TITLE_PHASE=phase,BAE_TITLE_DIALOG=str(dialog))
   app=Bae(str(exe),str(work),settings=attributes)
   try:
    app.front()
    assert app.scale()==pct/100
    U.SetCursorPos(4,4)
    for box in ('update','dialog'):
     if box=='dialog':
      dialog.touch()
     for _ in range(120):
      if (work/(box+'.txt')).is_file() and (work/(box+'.txt')).stat().st_size: break
      time.sleep(0.5)
     marker=work/(box+'.txt')
     if not marker.exists():
      print((work/'bae.txt').read_text(errors='replace')[-1000:])
     message=marker.read_text(encoding='utf-8')
     print(name,box,app.scale(),message,flush=True)
     time.sleep(3)
     if U.GetForegroundWindow()!=app.window:
      app.front()
      time.sleep(1)
     assert app.process.poll() is None and U.GetForegroundWindow()==app.window
     img=ImageGrab.grab()
     assert img.width>=1600 and img.height>=900
     img.save(shots/(name+'-'+box+'.png'))
     (shots/(name+'-'+box+'.txt')).write_text(message,encoding='utf-8')
   finally:
    if app.process.poll() is None:
     app.process.terminate()
     app.process.wait(timeout=20)
    app.log.close()
    time.sleep(1)
finally:
 if scale()!=original: scale(original)
assert len(list(shots.glob('*.png')))==8
