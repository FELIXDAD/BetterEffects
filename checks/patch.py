from pathlib import Path
import shutil
def edit(path,old,new,start=''):
 p=Path(path)
 s=p.read_text()
 i=s.index(start)
 if old not in s[i:]:raise ValueError((path,old))
 p.write_text(s[:i]+s[i:].replace(old,new,1))
def around(p,expr,label,start=''):
 edit(p,expr,'''{let _probe_start=std::time::Instant::now();let _probe_result='''+expr+''';eprintln!("PART '''+label+''' ms={:.3}",_probe_start.elapsed().as_secs_f64()*1000.);_probe_result}''',start)
shutil.copy('checks/huge.rs','apps/bae/src/document/huge.rs')
with Path("apps/bae/src/document.rs").open("a") as f:f.write('\npub mod huge;\n')
with Path("apps/bae/src/main.rs").open("a") as f:f.write('\npub use document::huge::probe;\n')
Path('apps/bae/main.rs').write_text('fn main(){bae_shell::probe()}\n')
edit('crates/bae-ui/src/dock.rs','    fn tab_rects(&self, ctx:', '    pub fn tab_rects(&self, ctx:')
edit('crates/bae-aex-runner/examples/takes_memory.rs','const TAKES: i32 = 1000;', 'const TAKES: i32 = 0;')
edit('crates/bae-aex-runner/examples/takes_memory.rs','take(megabytes.max(0) as usize * (1 << 20));','take(0);')
with open('crates/bae-model/src/sublayer.rs','a') as f:f.write('''
impl Sublayer {
 pub fn watch3751(&self)->Box<dyn Fn()->usize> {
   let v:Vec<_>=self.nodes.values().map(Arc::downgrade).collect();
   Box::new(move||v.iter().filter(|n|n.strong_count()!=0).count())
 }
}
''')
p='crates/bae-anim/src/eval.rs'
edit(p,'fn share_comp(stage: &Stage, comp: Arc<CompiledComp>) -> Arc<CompiledComp> {','''static WATCH3751: Mutex<Vec<Weak<CompiledComp>>> = Mutex::new(Vec::new());
pub fn watch3751()->(usize,usize,usize) {
 let mut w=WATCH3751.lock().unwrap();
 let total=w.len();
 w.retain(|v|v.strong_count()>0);
 (total,w.len(),w.iter().map(|v|v.strong_count()).sum())
}
fn share_comp(stage: &Stage, comp: Arc<CompiledComp>) -> Arc<CompiledComp> {
 if comp.layers.len()==300 { WATCH3751.lock().unwrap().push(Arc::downgrade(&comp)); }
''')
with open('crates/bae-anim/src/lib.rs','a') as f:f.write('\npub use eval::watch3751;\n')
root='crates/bae-ui-motion/src/'
with open(root+'lib.rs','a') as f:f.write('''
pub static WATCH3751:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn probe_purge3751(s:&SharedSession){s.lock().purge+=1;}
''')
edit(root+'viewer/mod.rs','let session = common::session(cx.resources);','''if crate::WATCH3751.swap(false,std::sync::atomic::Ordering::Relaxed) {
  if let Some(g)=self.gpu.as_ref(){g.report3751();}else{println!("NO GPU VIEW");}
 }
 let session = common::session(cx.resources);''','fn ui(&mut self, ui: &mut Ui, cx: &mut PanelContext')
with open(root+'gpu_preview.rs','a') as f:f.write('''
impl GpuPreview {
 pub(crate) fn report3751(&self) {
   println!("VIEW pool={:?} cache={:?}",self.engine.renderer.pool_stats(),self.engine.renderer.frame_cache().stats());
   self.playback.report3751();
 }
}
''')
edit(root+'playback/kept.rs','    #[cfg(test)]\n    pub(super) fn list(', '    pub(super) fn list(')
with open(root+'playback.rs','a') as f:f.write('''
impl PlaybackPreview {
 pub(crate) fn report3751(&self) {
  let s=self.shared.state.lock().unwrap();
  let c=&s.cache;
  println!("PREVIEW demand={:?} running={} queued={} current={:?} gpu={:?} ram={:?} total_ram={} kept={:?}",s.demand.as_ref().map(|d|d.scene.key.path.as_str()),self.running,s.queued.len(),c.scene.as_ref().map(|k|k.path.as_str()),c.frames.stats(),c.ram.stats(),c.ram_budget.bytes(),c.kept.list());
 }
}
''')
edit('apps/bae/src/view_state.rs','fn remember(app: &App, doc: &mut Document)', 'pub fn remember(app: &App, doc: &mut Document)')
if "    #[cfg(test)]\n    pub fn workbench(" in Path("apps/bae/src/ui/workspace.rs").read_text(): edit('apps/bae/src/ui/workspace.rs','    #[cfg(test)]\n    pub fn workbench(&mut self)', '    pub fn workbench(&mut self)')
for after,phase in [('engine.renderer.set_continuous_preview(false);','pause'),('engine.renderer.rest();','rest')]:
 edit(root+'playback.rs',after,after+'println!("WORKER '+phase+' pool={:?}",engine.renderer.pool_stats());')
with open(root+'lib.rs','a') as f:f.write('''
pub static FIRST3751:std::sync::Mutex<Option<std::time::Instant>>=std::sync::Mutex::new(None);
''')
edit(root+'viewer/mod.rs','                    completed = Some(image);','''                    if let Some(t)=crate::FIRST3751.lock().unwrap().take(){println!("FIRST_VIEW us={}",t.elapsed().as_micros());}
                    completed = Some(image);''','if let Some((image, actual, errors)) = gpu.playback.poll(')

edit("apps/bae/src/document/huge.rs","EXIT_TEST", """bae_ui_motion::release_project(x.app.resources(),x.ws.workbench());
assert!(!x.session.lock().is_playing());
assert!(!x.ws.workbench().has_instance(&"composition".into()));
println!("EXIT released");""" if "pub fn release_project(" in (Path(root)/"lib.rs").read_text() else "")
