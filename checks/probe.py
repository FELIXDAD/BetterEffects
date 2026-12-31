from pathlib import Path
import shutil
base=Path('crates/bae-ui-motion/src')
def sub(p,a,b):
 p=Path(p)
 s=p.read_text()
 assert s.count(a)==1,(p,a,s.count(a))
 p.write_text(s.replace(a,b))
def tap(p,fn,i):
 p=Path(p)
 s=p.read_text()
 n=s.index('{',s.index('fn '+fn+'('))+1
 p.write_text(s[:n]+f'\nlet _time3653=bae_model::Metrics3653::new({i});\n'+s[n:])
with open('crates/bae-model/src/lib.rs','a') as f:f.write('''
thread_local! {
    static READS3653:std::cell::Cell<u64>=const {std::cell::Cell::new(0)};
    static TRACING3653:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static STATS3653:std::cell::Cell<[u64;25]>=const {std::cell::Cell::new([0;25])};
}
pub struct Metrics3653(usize,std::time::Instant,u64);
impl Metrics3653 {
 pub fn new(i:usize)->Self{Self(i,std::time::Instant::now(),READS3653.get())}
 pub fn reset(trace:bool){TRACING3653.set(trace);READS3653.set(0);STATS3653.set([0;25]);}
 pub fn end()->[u64;25]{TRACING3653.set(false);let mut d=STATS3653.get();d[0]=READS3653.get();d}
 #[inline]
 pub fn read(name:&str){
    let n=READS3653.get()+1; READS3653.set(n);
    if TRACING3653.get() && (n==1100 || n==8001 || n==19001 || n==46003 || n==93001 || n==180001 || n==616001){
        eprintln!("TRACE {n} {name} {}",std::backtrace::Backtrace::force_capture());
    }
 }
}
impl Drop for Metrics3653 {
 fn drop(&mut self){
 let mut d=STATS3653.get();let i=self.0*3+1;
 d[i]+=1;d[i+1]+=self.1.elapsed().as_nanos() as u64;d[i+2]+=READS3653.get().saturating_sub(self.2);
 STATS3653.set(d);
 }
}
''')
sub('crates/bae-model/src/attr_map.rs','pub fn get(&self, name: &str) -> Option<&AttrSpec> {','pub fn get(&self, name: &str) -> Option<&AttrSpec> {crate::Metrics3653::read(name);')
sub('crates/bae-ui/src/dock.rs','    fn tab_rects(&self, ctx:', '    pub fn tab_rects(&self, ctx:')
for i,(p,fn) in enumerate([('session','lock'),('render_queue','lock'),('footage_status','scan'),('project','ui'),('viewer/mod','ui'),('timeline/mod','ui'),('project','rows'),('session','sync_playback')]):
 tap(base/(p+'.rs'),fn,i)
with (base/'tests.rs').open('a') as f:f.write('\nmod panel3653;\n')
shutil.copyfile('checks/panel.rs',base/'tests/panel3653.rs')
