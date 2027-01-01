"""Show the same synthetic composition in five panel widths for all state and scale pairs."""
import json, os, subprocess as sp, sys, itertools
from pathlib import Path
assert os.environ.get('GITHUB_ACTIONS')=='true' and os.name=='nt'
from PIL import Image,ImageChops
phase=sys.argv[1]
folder=Path('screenshots/tracker')/phase
folder.mkdir(parents=True,exist_ok=True)
root=Path("example-tracker").resolve()
root.mkdir(exist_ok=True)
bmp=root/"shot.bmp"
widths=[35,174,245,300,460]
h=316
sheet=','.join(f'tracker@{w}x{h}' for w in widths)
size=f'{sum(widths)+4*(len(widths)-1)}x{h}'
create='tracker.create{"layer":"/comps/Main/layers/Star","center":[240,220]}'
mode='tracker.configure{"tracker":"/comps/Main/layers/Star/motion_trackers/tracker_2","values":{"track_type":{"type":"enum","value":"perspective"}}}'
errors=[]
for lang,skin,dpi in itertools.product(("en","zh-CN"),("darkest","light"),(1,1.25,1.5,2)):
    rows=[]
    label=f'{lang}-{skin}-{round(dpi*100)}'
    for count in range(3):
        bmp.unlink(missing_ok=True)
        args=','.join([create]*count+([mode] if count==2 else []))
        env=dict(os.environ,BAE_HOME=str(root/'home'),BAE_LANG=lang,BAE_SMOKE_SIZE=size,BAE_SMOKE_PANELS=sheet,BAE_SMOKE_INVOKE=args,BAE_SMOKE_DEMO='1',BAE_SMOKE_SCALE=str(dpi),BAE_SMOKE_SCREENSHOT=str(bmp))
        if skin=='light': env['BAE_SMOKE_SKIN']='vscode-light'
        r=sp.run([sys.argv[2],'--headless','--smoke-test','7'],env=env,capture_output=True,timeout=85)
        log=(r.stdout+r.stderr).decode("utf-8","replace")
        if r.returncode or not bmp.exists():raise RuntimeError(log[-1000:])
        im=Image.open(bmp).convert('RGB')
        rows.append(im)
        labels=' '.join(s[5:] for s in log.splitlines() if s.startswith('TEXT '))
        if skin=="darkest" and dpi==1: print("RESULT",phase,label,count,labels[:410])
        if count>0 and not ImageChops.difference(rows[-1],rows[-2]).getbbox():
            print('Incorrect state',label,count,labels,log[-450:])
            errors.append((label,count))
    output=Image.new('RGB',(im.width,im.height*3+8),(92,92,92))
    for j,row in enumerate(rows):output.paste(row,(0,(im.height+4)*j))
    output.save(folder/(label+'.png'))
    if phase=='after':
        base=Image.open(folder.parent/'before'/(label+'.png')).convert('RGB')
        print('RESULT',label,ImageChops.difference(base,output).getbbox())
assert not errors,errors[:5]
