from pathlib import Path
import os,json,subprocess,sys,time,shutil
root=Path.cwd()
os.environ.update(BAE_AEX_RUNNERS="1",RAYON_NUM_THREADS="2",BAE_REQUIRE_GPU="1",BAE_GPU_VALIDATION="0")
pairs=sys.argv[1:]
if not pairs:
 pairs=['survey']
 os.environ.update(HOME=str(root/'home'),BAE_HOME=str(root/'home'))
out=root/'output'
out.mkdir(exist_ok=True)
jobs=json.loads((root/'profiles.json').read_text(encoding='utf-8'))
known={p:set() for p in pairs}
for p in pairs:
 log=out/(p+'.log')
 if log.is_file():
  for s in log.read_text(encoding="utf-8",errors="replace").splitlines():
   if s.startswith(('ROW\t','MISSING\t','FAILED\t')):known[p].add(tuple(s.split('\t')[1:3]))
def check():
 if sys.platform!='darwin':return
 if shutil.disk_usage(root).free < 8*1024**3:raise RuntimeError('disk')
 m=subprocess.check_output(['memory_pressure','-Q'],text=True)
 if int(m.split()[-1].strip('%'))<15:raise RuntimeError('memory')
def run(p,batch):
 while batch:
  check()
  path=root/'batch.json'
  path.write_text(json.dumps(batch))
  log=out/(p+'.log')
  with log.open('a') as f:
   start=f.tell()
   try:
    proc=subprocess.run([str(root/p),'--exact','survey','--nocapture','--test-threads=1'],stdout=f,stderr=subprocess.STDOUT,env={**os.environ,"JOBS":str(path)},timeout=1200)
    code=proc.returncode
   except subprocess.TimeoutExpired:code='timeout'
  s=log.read_bytes()[start:].decode('utf-8','replace')
  rows=[r for r in s.splitlines() if r.startswith(('ROW\t','MISSING\t'))]
  starts=[r for r in s.splitlines() if 'BEGIN\t' in r]
  if len(rows)==len(batch):break
  if len(starts)!=len(rows)+1:raise RuntimeError((p,s[-900:]))
  bad=batch[len(rows)]
  with log.open('a') as f:print('FAILED',*bad[:2],code,sep='\t',file=f)
  print('FAILED',p,*bad[:2],code,flush=True)
  batch=batch[len(starts):]
for k in range(0,len(jobs),20):
 for p in (pairs if (k//20)%2==0 else pairs[::-1]):
  batch=[j for j in jobs[k:k+20] if tuple(j[:2]) not in known[p]]
  if batch:run(p,batch)
 print(k+len(jobs[k:k+20]),len(jobs),jobs[k][0],flush=True)
