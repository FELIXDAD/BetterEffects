import subprocess as sp,os,sys,time,csv,io
from pathlib import Path
out=Path('results')
os.environ.update(BAE_LANG='en',BAE_HOME=os.environ["RUNNER_TEMP"]+'/ofx-home')
app=sp.Popen(['target/debug/bae',str(out.resolve()/'ofx.bae')],stdout=open(out/'app.log','wb'),stderr=sp.STDOUT)
def x(*a):
 return sp.run(['xdotool',*map(str,a)],text=True,stdout=sp.PIPE,check=False).stdout.strip()
def shot(name):
 time.sleep(2)
 f=out/(name+'.png')
 sp.run(['import','-window','root',str(f)],check=True)
 return f
def locate(f,box,labels):
 image=sp.check_output(['convert',str(f),'-crop',box,'+repage','-resize','300%','-negate','-colorspace','Gray','-auto-level','png:-'])
 words=sp.check_output(['tesseract','stdin','stdout','--psm','11','tsv'],input=image).decode()
 rows=[r for r in csv.DictReader(io.StringIO(words),delimiter='\t',quoting=csv.QUOTE_NONE) if r.get('text','').strip()]
 print(f,box,' '.join(r['text'] for r in rows)[:1200],flush=True)
 bx,by=map(int,box.split('+')[1:])
 for r in rows:
  if r['text'].lower().strip('.,:>|') in labels:
   return (bx+int((int(r['left'])+int(r['width'])/2)/3),by+int((int(r['top'])+int(r['height'])/2)/3))
try:
 for _ in range(120):
  win=x('search','--onlyvisible','--pid',app.pid)
  if win: break
  time.sleep(0.5)
 win=win.splitlines()[-1]
 x('windowsize',win,1600,1080,'windowmove',win,0,0,'windowfocus',win)
 time.sleep(7)
 shot('start')
 x('key','Escape','sleep',1,'key','Return','sleep',1,'key','Escape')
 x('key','ctrl+a')
 f=shot('editor')
 pt=locate(f,'1100x45+0+0',{'effect','effects'}) or (248,12)
 x('mousemove',*pt,'sleep',0.5,'click',1)
 f=shot('categories')
 left=max(0,pt[0]-60)
 pt2=locate(f,f'320x1040+{left}+25',{'openfx','openfx>','openex','openfx®','openfx»','openfx.'})
 if pt2:
  x('mousemove',*pt2,'sleep',2)
  f=shot('openfx')
  pt3=locate(f,f'700x260+{pt2[0]}+{min(810,max(0,pt2[1]-100))}',{'drawsuite','draw','drawsulte','drawsuiteexample'}) or (570,pt2[1])
  if pt3:
   x('mousemove',pt3[0],pt2[1],'sleep',0.3,'mousemove',*pt3)
   shot('drawmenu')
   x('click',1)
   shot('applied')
   x('key','F3','sleep',1)
   shot('controls')
   x('mousemove',802,430,'sleep',1)
   shot('hover')
   x('mousedown',1,'sleep',1)
   shot('held')
   for i in range(1,13):
    x('mousemove',802+i*11,430-i*5,'sleep',0.15)
   shot('moving')
   x('mouseup',1,'sleep',1)
   shot('dragged')
   x('mousemove',1030,478,'sleep',1)
   shot('released')
finally:
 app.terminate()
