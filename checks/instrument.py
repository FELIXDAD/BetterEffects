from pathlib import Path
import re
def sub(f,old,new):
 p=Path(f); s=p.read_text(); assert s.count(old)==1,(f,old,s.count(old))
 p.write_text(s.replace(old,new))
def tap(f,fn,idx,extra=''):
 p=Path(f); s=p.read_text(); i=s.index('{',s.index('fn '+fn+'('))+1
 p.write_text(s[:i]+'\nlet _clock3491=bae_model::Probe3491::new('+str(idx)+');'+extra+'\n'+s[i:])
f='tools/windows/bae_window.py'
sub(f,'[exe, "--log", log]','[exe, "--log", log]+json.loads(os.environ["EXTRA3491"])')
sub(f,'urlopen(request, timeout=30)','urlopen(request, timeout=480)')
f=Path('crates/bae-aex-runner/examples/asks_first.rs')
s=f.read_text();f.write_text(s[:s.index('o.out_flags = (')]+'o.out_flags = ae::PF_OutFlag_CUSTOM_UI as _;'+s[s.index(') as _;',s.index('o.out_flags = ('))+7:])
sub(f,'o.out_flags |= ae::PF_OutFlag_SEND_DO_DIALOG as ae::PF_OutFlags;','')
f=Path('crates/bae-aex-runner/examples/takes_memory.rs')
sub(f,'const TAKES: i32 = 1000;', 'const TAKES: i32 = 0;')
sub(f,'take(megabytes.max(0) as usize * (1 << 20));','')
s=f.read_text();f.write_text(s[:s.index('std::thread::sleep(time().unwrap_or_default());')]+'0'+s[s.index('\n    }\n}',s.index('std::thread::sleep(time().unwrap_or_default());')):])
with open('crates/bae-model/src/lib.rs','a') as log:
 log.write('''
use std::sync::atomic::{AtomicU64 as ProbeCount, Ordering::Relaxed as PROBE_ORD};
thread_local!{pub static MEAS3491:std::cell::Cell<[u64;38]>=const {std::cell::Cell::new([0;38])};}
pub static ASYNC3491:[ProbeCount;6]=[const { ProbeCount::new(0) };6];
pub struct Probe3491(usize,std::time::Instant);
impl Probe3491 {
 pub fn new(i:usize)->Self{Self(i,std::time::Instant::now())}
 pub fn update(i:usize,n:u64){MEAS3491.with(|d|{let mut a=d.get();a[i]=n;d.set(a)})}
 pub fn count(i:usize){ASYNC3491[i].fetch_add(1,PROBE_ORD);}
 pub fn report(a:u128,b:u128,c:u128){
   use std::io::Write as _;
   static LOG:std::sync::OnceLock<std::sync::Mutex<std::fs::File>>=std::sync::OnceLock::new();
   let Some(p)=std::env::var_os("METRIC3491") else{return};
   let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros();
   let mut f=LOG.get_or_init(||std::sync::Mutex::new(std::fs::OpenOptions::new().append(true).create(true).open(p).unwrap())).lock().unwrap();
   let v=MEAS3491.with(|d|d.replace([0;38]));
   let w=ASYNC3491.each_ref().map(|x|x.swap(0,PROBE_ORD));
   let _=writeln!(f,"[{now},{a},{b},{c},{v:?},{w:?}]");
 }
}
impl Drop for Probe3491{ fn drop(&mut self){
 let elapsed=self.1.elapsed().as_nanos() as u64;
 MEAS3491.with(|d|{let mut a=d.get();a[self.0*2]+=1;a[self.0*2+1]+=elapsed;d.set(a);})
}}
''')
f='apps/bae/src/shell/mod.rs'
tap(f,'run_aex_idle',0)
sub(f,'self.drawing = took.saturating_sub(waited);','self.drawing = took.saturating_sub(waited);bae_model::Probe3491::report(took.as_micros(),waited.as_micros(),ui_took.as_micros());')
tap('crates/bae-aex/src/effect/idle.rs','have_idle_time',1,'bae_model::Probe3491::count(0);')
tap('crates/bae-aex-host/src/ipc.rs','send',2,'''bae_model::Probe3491::count(match request {Request::Render{..}=>1,Request::Idle{..}=>2,Request::Dialog{..} | Request::DialogPixels{..}=>3,_=>4});''')
base='crates/bae-ui-motion/src/'
tap(base+'viewer/mod.rs','ui',3)
tap(base+'viewer/mod.rs','evaluate',4,'bae_model::Probe3491::count(5);')
for n,fn in enumerate(['show','params','own_control'],5):tap(base+'effects/controls.rs',fn,n)
f=base+'timeline/mod.rs'
tap(f,'ui',8)
tap(f,'rows',9)
tap(f,'layer_list',10)
old='let comp_layers = &layers.paths;'
sub(f,old,old+'''
static OPEN:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
if !comp_layers.is_empty() && !OPEN.load(std::sync::atomic::Ordering::Relaxed)
 && std::env::var_os("OPEN3491").is_some_and(|p|std::path::Path::new(&p).is_file()){
 for layer in comp_layers{self.open_all(stage,layer,layer.as_str(),true);}
 self.rows=None; OPEN.store(true,std::sync::atomic::Ordering::Relaxed);
}''')
old='let rows = self.rows(stage, &layers, &s);'
sub(f,old,old+'''
for (i,v) in [rows.len() as u64,comp_layers.len() as u64,s.is_playing() as u64,s.dragging_time as u64,s.time(&info.path).0 as u64].into_iter().enumerate(){bae_model::Probe3491::update(26+i,v);}''')
f=base+'timeline/header.rs';old='let p = ui.painter().with_clip_rect(ruler);'
sub(f,old,old+'''
for(i,v)in [axis.left,axis.width,head.top()+19.0].into_iter().enumerate(){bae_model::Probe3491::update(31+i,(v*ui.ctx().pixels_per_point()).round() as u64);}''')
f=base+'playback.rs'
old='self.shown = Some(slot);\n            shown_current = true;'
sub(f,old,'''bae_model::Probe3491::update(34,1); bae_model::Probe3491::update(35,slot.time.0 as u64);'''+old)
f='apps/bae/src/shell/mod.rs'
old='bae_model::Probe3491::report(took.as_micros(),waited.as_micros(),ui_took.as_micros());'
sub(f,old,'')
old='if presented {\n            if self.last_present.is_none()'
sub(f,old,'''bae_model::Probe3491::update(25,presented as u64);
bae_model::Probe3491::report(frame_start.elapsed().as_micros(),waited.as_micros(),ui_took.as_micros());
'''+old)
sub('crates/bae-model/src/lib.rs','let _=writeln!(f,"[{now},{a},{b},{c},{v:?},{w:?}]");','let _=f.write_all(format!("[{now},{a},{b},{c},{v:?},{w:?}]\\n").as_bytes());')
f=base+'playback.rs'
old='state.followed |= shown_current;'
sub(f,old,old+'''
let src=if state.cache.frames.contains(&frame_key){1}else if state.cache.ram.contains(&frame_key){2}else{0};
let same=self.shown.as_ref().is_some_and(|s|s.time==time);
bae_model::Probe3491::update(36,src);
bae_model::Probe3491::update(37,match (same,shown_current){(true,true)=>1,(true,false)=>2,(false,true)=>3,_=>4});
''')
old='self.shown = Some(slot.slot.clone());\n            shown_current = slot.current;'
sub(f,old,old+'''bae_model::Probe3491::update(34,2);bae_model::Probe3491::update(35,slot.time.0 as u64);''')
tap(base+'timeline/mod.rs','build_rows',11)
tap(base+'effects/controls.rs','shown_value',12)
f=Path('crates/bae-aex-runner')
with (f/'Cargo.toml').open('a') as manifest:
    for n in range(25):
        name='probe%02d'%n
        manifest.write('\n[[example]]\nname = "'+name+'"\ncrate-type = ["cdylib"]\n')
        p=f/'examples'/'takes_memory.rs'
        p.with_name(name+'.rs').write_text(p.read_text().replace('Takes Memory','Load %02d'%n))
f=Path('crates/bae-media/src/memory.rs')
sub(f, 'let mut card = crate::media_foundation::on_the_card();','''let mut card = if test_budget() {
   Some(OnTheCard { total: TEST_CARD, free: TEST_CARD - used - test_plugin_bytes(), away:0 })
} else {crate::media_foundation::on_the_card()};''')
sub(f,'pub fn gpu_memory() -> Option<GpuMemory> {','''pub fn gpu_memory() -> Option<GpuMemory> {
 if test_budget() {return Some(GpuMemory{total:TEST_CARD,budget:6<<30,used:TEST_APP,beside:None});}
''')
p=f.read_text()
a=p.index('fn crowded(memory:');b=p.index('/// What a GPU that shares',a)
portion=p[a:b].replace('system::graphics_card_users()', 'test_users()').replace('system::graphics_card_used()', 'test_used()')
assert portion.count('test_users()')==1 and portion.count('test_used()')==1
f.write_text(p[:a]+portion+p[b:]+'''
const TEST_CARD:u64=8<<30;
const TEST_APP:u64=TEST_CARD-TEST_CARD/5-(4<<30)+(17<<20);
fn test_budget()->bool{std::env::var_os("PROBE3491_LIST").is_some()}
fn test_pids()->Vec<u32>{
 std::env::var_os("PROBE3491_LIST").and_then(|p|std::fs::read_to_string(p).ok()).unwrap_or_default().split_whitespace().map(|n|n.parse().unwrap()).collect()
}
fn test_plugin_bytes()->u64{if test_pids().len()==25{4<<30}else{0}}
fn test_used()->Option<u64>{if !test_budget(){return system::graphics_card_used()}Some(TEST_APP+test_plugin_bytes())}
fn test_users()->Vec<(u32,u64)>{
 if !test_budget(){return system::graphics_card_users();}
 let mut v=vec![(std::process::id(),TEST_APP)];let bytes=test_plugin_bytes();
 for (i,pid) in test_pids().into_iter().enumerate(){v.push((pid,bytes/25+u64::from((i as u64)<bytes%25)))}
 v
}
''')
key='watcher.look(memory, shared && system_is_out(), Instant::now());'
sub(f,key,'''let prev_scale=cache_scale();
'''+key+'''
if test_budget(){
 tracing::info!("PROBE3491 used={} total={} budget={} limit={} plugins={} count={} prev={} scale={} frames={}",memory.used,memory.total,memory.budget,memory.limit(),test_plugin_bytes(),test_pids().len(),prev_scale,cache_scale(),rendered().bytes());
}''')
if 'let plugins = RUNNERS.get().map_or_else' in f.read_text():
 old='let plugins = RUNNERS.get().map_or_else(Vec::new, |list| list());'
 sub(f,old,old+'''if test_budget(){tracing::info!("PROBE3491 recognized={} of {}",test_pids().iter().filter(|p|plugins.contains(p)).count(),test_pids().len());}''')
