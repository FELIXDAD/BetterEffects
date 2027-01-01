from pathlib import Path
import re
def metrics(file):
 text=Path(file).read_text(encoding="utf-8",errors="replace")
 rows=re.findall(r'(\d(?:\.\d+)?x) ([^:\n]+): (-?\d+\.\d\d) vs (-?\d+\.\d\d) px',text)
 data={(a,b):(float(x),float(y)) for a,b,x,y in rows}
 found={(scale,name):pair for (scale,name),pair in data.items() if name in ['regular','bold','home button','重启并更新','稍后','合成','中文']}
 print(file,len(found),flush=True)
 assert len(found)==28,found
 return found
a=metrics('before.log')
b=metrics('after.log')
assert a==b,[(k,a[k],b.get(k)) for k in a if b.get(k)!=a[k]]
print('Body, controls and buttons are unchanged at four scales')
text=Path('after.log').read_text(encoding='utf-8',errors='replace')
assert re.search(r'test result: ok\. 3 passed; 0 failed',text)
for scale in ['1','1.25','1.5','2']:
 assert scale+'x update version: ' in text
