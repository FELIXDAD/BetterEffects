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
sub('crates/bae-ui-motion/Cargo.toml','[dev-dependencies]','[dev-dependencies]\nbae-plugin.workspace=true')
p=Path('crates/bae-aex-runner/examples/takes_memory.rs')
p.write_text(p.read_text().replace('const TAKES: i32 = 1000;', 'const TAKES: i32 = 0;').replace('take(megabytes.max(0) as usize * (1 << 20));','take(0);'))
with (base/'lib.rs').open('a') as f:f.write('''
#[track_caller]
fn tracked3653<'a,T>(m:&'a std::sync::Mutex<T>, tag:&'static str)->std::sync::MutexGuard<'a,T> {
    use std::{sync::{Mutex,OnceLock,TryLockError},panic::Location,collections::HashMap,backtrace::Backtrace};
    type Owner=(&'static Location<'static>,std::thread::ThreadId,Option<std::sync::Arc<Backtrace>>);
    static HELD:OnceLock<Mutex<HashMap<usize,Owner>>>=OnceLock::new();
    let held=HELD.get_or_init(Default::default);
    let key=std::ptr::from_ref(m) as usize;
    let now=std::time::Instant::now();
    let mut previous=None;
    let locked=match m.try_lock(){
        Ok(v)=>v,
        Err(TryLockError::WouldBlock)=>{
            previous=held.lock().unwrap().get(&key).cloned();
            m.lock().unwrap()
        }
        Err(_)=>panic!()
    };
    let us=now.elapsed().as_micros();
    let owner=std::thread::current();
    let bt=if owner.name().is_none_or(|name|!name.contains("panel_switch_3653")) {
        Some(std::sync::Arc::new(Backtrace::force_capture()))
    }else{None};
    held.lock().unwrap().insert(key,(Location::caller(),owner.id(),bt));
    if us>100 && let Some((caller,id,stack))=previous {
        eprintln!("CONTENDED {tag} {us}us {} by {:?} held at {caller} by {id:?} holder={stack:?} waiter={}",Location::caller(),owner.id(),Backtrace::force_capture());
    }
    locked
}
''')
for name in ['session','render_queue','playback','footage_status']:
 p=base/(name+'.rs')
 text=p.read_text()
 targets=['self.0'] if name in ['render_queue','session'] else ['self.shared.state','shared.state','self.state'] if name=='playback' else ['self.state','shared']
 for target in targets:
    text=text.replace(target+'.lock().unwrap()',f'crate::tracked3653(&{target},"{name}")')
 if name in ['render_queue','session']:
    text=text.replace('    pub fn lock(&self)', '    #[track_caller]\n    pub fn lock(&self)')
 p.write_text(text)
p=Path("crates/bae-model/src/lib.rs")
s=p.read_text().replace('n==1100 ||', 'n==50 || n==228 || n==420 || n==615 || n==806 || n==1100 || n==1329 || n==1555 || n==1750 || n==2000 || n==2503 || n==3848 || n==4900 ||')
p.write_text(s)
