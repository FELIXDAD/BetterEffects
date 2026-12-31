from pathlib import Path
src=Path('crates')
clock='''
struct Measure(&'static str, u128);
impl Measure {
    fn stamp() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() }
    fn new(name: &'static str)->Self { Self(name, Self::stamp()) }
}
impl Drop for Measure {
    fn drop(&mut self) {
        use std::io::Write;
        let end=Self::stamp();
        if end.saturating_sub(self.1)<100 && !self.0.starts_with("plugin") && !self.0.starts_with("cmd") {return}
        if let Some(name)=std::env::var_os("BAE_PROBE_LOG") {
            if let Ok(mut f)=std::fs::OpenOptions::new().append(true).create(true).open(name) {
                let _=f.write_all(format!("{} {} {} {}\\n",self.1,end,std::process::id(),self.0).as_bytes());
            }
        }
    }
}
'''
def mark(f,steps,extra=[]):
    p=Path(f); s=p.read_text()
    for tag,label in steps:
        a=s.index(tag)
        b=s.index('{',a)+1
        s=s[:b]+'\n        let _measure = Measure::new("'+label+'");'+s[b:]
    for start,stop,label in extra:
        a=s.index(start)
        b=s.index(stop,a)
        s=s[:a]+'let _m = Measure::new("'+label+'");\n        '+s[a:b]+'drop(_m);\n        '+s[b:]
    p.write_text(s.replace('Measure::new("b64.', 'super::Measure::new("b64.')+clock)
mark('crates/bae-model/src/value.rs', [('pub fn encode(data: &[u8])','b64.encode'),('pub fn decode(s: &str)','b64.decode')])
mark('crates/bae-model/src/sublayer.rs',[('fn diff(old:', 'diff'),('fn diff_attr(', 'diff.attr')])
mark('crates/bae-aex/src/effect/dialog.rs',[('pub fn prepare(self, stage:', 'command.prepare'),('fn changes(', 'changes')])
mark('crates/bae-aex/src/effect.rs',[('fn kept(params:', 'context.kept')])
mark('apps/bae/src/shell/aex_dialog.rs',[('fn join_step(', 'command.join'),('fn apply_aex_answer(', 'apply')])
mark('apps/bae/src/document.rs',[('pub fn run_with_output(', 'command.run')])
mark('crates/bae-aex-runner/src/host/kept.rs',[('fn pack(', 'plugin.pack'),('fn sequence(', 'plugin.sequence'),('fn flattened(', 'plugin.flatten'),('fn changed(', 'plugin.changed'),('fn packed(', 'plugin.writehandle')])
mark('crates/bae-aex-runner/src/main.rs',[('fn instance(\n        &mut self,', 'instance'),('fn send(output:','ipc.answer'),('fn answer_with_scene(', 'ipc.return')],[('let mut request: Request = match serde_json::from_slice(&bytes)', 'let scene = match &mut request {', 'ipc.parseRequest')])
mark('crates/bae-aex-host/src/ipc.rs',[('fn send(&mut self, request:', 'ipc.request'),('fn reply(&mut self, message:', 'ipc.parseReply'),('fn told(&mut self, instance:', 'ipc.dedup'),('fn id(data: &bae_model::Bytes)', 'ipc.hash'),('fn share(&mut self)', 'ipc.share'),('pub fn receive(&mut self)', 'ipc.open')])
mark('crates/bae-ipc/src/lib.rs',[('pub fn write_message(', 'ipc.write')],[('let bytes = serde_json::to_vec(value)', 'w.write_all(&(bytes.len()', 'ipc.serialize')])
mark('crates/bae-ui-motion/src/playback.rs',[('pub(super) fn poll(', 'play.poll'),('fn ready(shared:', 'play.ready'),('fn deliver(\n','play.deliver')])
mark('crates/bae-aex/src/gpu_frame.rs',[('fn map(gpu:', 'gpu.map'),('pub fn deliver(', 'gpu.deliver')])
mark('apps/bae/src/shell/mod.rs',[('fn redraw(&mut self, event_loop:', 'ui.redraw')])
mark('apps/bae/src/ui/renderer.rs',[('pub fn render(', 'ui.gpu')])
p=Path('crates/bae-aex/src/effect.rs')
s=p.read_text()
for method,label in [('fn start_own(&self,','fx.start'),('fn render_cpu(', 'fx.cpu'),('fn with_served_input<T>(', 'fx.served'),('fn flush(ctx:', 'gpu.flush'),('fn render_ahead(', 'fx.ahead'),('fn pre_render(', 'fx.pre')]:
    a=s.index('{',s.index(method))+1
    s=s[:a]+'\n let _probe=Measure::new("'+label+'");'+s[a:]
a=s.index('let index = ctx.gpu.queue().submit([recorded.finish()]);',s.index('fn flush(ctx:'))
b=s.index('ctx.gpu\n',a)
s=s[:a]+'let _m=Measure::new("gpu.submit");'+s[a:b]+'drop(_m);let _n=Measure::new("gpu.wait");'+s[b:]
p.write_text(s)
p=Path('crates/bae-ui-motion/src/viewer/mod.rs')
s=p.read_text()
key='let hint = updating.map('
assert key in s
s=s.replace(key,'if let Some(name)=&updating { tracing::info!("SCENE_HINT {name}"); }\n            '+key)
p.write_text(s)
p=Path('crates/bae-aex/src/effect.rs')
s=p.read_text()
needle='let kept = held.is_some();'
assert s.count(needle)==1
p.write_text(s.replace(needle,needle+'''
            drop(Measure::new(if kept { "plugin.input_kept" } else { "plugin.input_new" }));
            if !others.is_empty(){drop(Measure::new("plugin.others"));}
            if matches!(&frames, crate::gpu_frame::FrameBuffers::Staged { .. }) {drop(Measure::new("plugin.staged"));}
'''))
