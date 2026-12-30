"""ink.py bae.exe out: how much a faux bold text with a stroke covers in what this computer renders, against After Effects 26.2.1 (Arial 80 px, HIlb)"""
import json,os,subprocess,sys
from PIL import Image
exe,out=(os.path.abspath(a) for a in sys.argv[1:3]); os.makedirs(out,exist_ok=True); env={**os.environ,'BAE_HOME':os.path.join(out,'home')}
S='''var W=[4,12]; for(var w=0;w<2;w++) for(var k=0;k<3;k++){ var c=app.project.items.addComp("I"+W[w]+k,240,160,1,1,25), l=c.layers.addText("HIlb"), p=l.property("ADBE Text Properties").property("ADBE Text Document"), d=p.value; d.font="ArialMT"; d.fontSize=80; d.applyFill=k!=1; d.fillColor=[1,1,1]; d.applyStroke=true; d.strokeColor=[1,0,0]; d.strokeWidth=W[w]; d.strokeOverFill=k==2; d.fauxBold=true; p.setValue(d); l.property("ADBE Transform Group").property("ADBE Position").setValue([40,110]); } app.project.save(new File("%s")); 1'''%os.path.join(out,'ink.bae').replace('\\','/')
m=[{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}},{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"script_run","arguments":{"source":S}}}]
r=subprocess.run([exe,'mcp','--permission','any-layer'],input='\n'.join(map(json.dumps,m))+'\n',capture_output=True,text=True,encoding='utf-8',env=env); print(r.stdout[-200:])
AE={(4,0):(3746,4538),(4,1):(0,3385),(4,2):(1153,4538),(12,0):(3746,8239),(12,1):(0,8239),(12,2):(0,8239)}
for (w,k),(white,ink) in AE.items():
    f=os.path.join(out,f'i{w}{k}.png'); r=subprocess.run([exe,'render',os.path.join(out,'ink.bae'),'--comp',f'I{w}{k}','--frame','0','--alpha','background','-o',f],capture_output=True,text=True,encoding='utf-8',env=env)
    if not os.path.exists(f): print('RESULT BAD',w,k,r.stderr[-200:]); continue
    px=list(Image.open(f).convert('RGB').getdata()); a=sum(p[1] for p in px)/255; b=sum(max(p) for p in px)/255; ok=abs(a-white)<0.025*4538 and abs(b/ink-1)<0.025; print('RESULT','ok ' if ok else 'BAD',f'stroke {w}',['under the fill','alone','over the fill'][k],f'white {a:.0f} of {white}, all {b:.0f} of {ink}',flush=True)
