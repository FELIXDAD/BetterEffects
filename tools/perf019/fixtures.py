from pathlib import Path
import shutil
d=Path(__file__).parent
base=Path('crates/bae-ui-motion/src')
def inject(p,a,b):
    s=p.read_text()
    assert s.count(a)==1,(p,a)
    p.write_text(s.replace(a,b))
def add(p,s):
    with p.open('a') as f:f.write('\n'+s+'\n')
p=base/'playback.rs'
if 'fn shown_viewport(' not in p.read_text():
    inject(p,'    pub(crate) fn shown_time(&self)', '''    pub(crate) fn shown_viewport(&self) -> Option<ViewportTextureId> {
        self.shown.as_ref().map(|s| s.id)
    }
    #[cfg(test)]
    pub(crate) fn shown_time(&self)''')
inject(p,'    pub(crate) fn shown_viewport(&self)', '''    pub(crate) fn compare_frame(&self, gpu: &bae_gpu::GpuContext, name: &str) {
        let path = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join(format!("{name}.raw"));
        let pixels=bae_gpu::transfer::read_texture(gpu,&self.shown.as_ref().unwrap().texture).unwrap().data;
        if std::env::var("LABEL").unwrap()=="base" {std::fs::write(&path,&pixels).unwrap();}
        else {assert!(std::fs::read(&path).unwrap()==pixels,"pixel difference: {name}");}
        println!("COMPARE {name} {}",pixels.len());
    }
    #[cfg(test)]
    pub(crate) fn shown_viewport(&self)''')
p=base/'tests/playback_sequence.rs'
s=p.read_text()
pair=(d/'sequence.txt').read_text()
s=s.replace('        if mode == Mode::Reverse {',pair.split('// RESULT')[0]+'\n        if mode == Mode::Reverse {',1)
s=s.replace('        worker.stop();',pair.split('// RESULT')[1]+'\n        worker.stop();',1)
s=s.replace('            slowest_poll =','            if shown==Some(seen.len() as i64) {worker.compare_frame(&gpu, &format!("sequence-{case}-{}",seen.len()));}\n            slowest_poll =',1)
s=s.replace("super::playback_4k::bench_gpu()","bae_gpu::testing::shared_context().unwrap()")
s=s.replace("[1; 2],", "if cfg!(windows) {[4;2]} else {[1;2]},")
s=s.replace('length.min(8.0)','length.min(6.0)').replace('300_i64 -','180_i64 -')
s=s.replace("if now >= run {", "if seen.len() >= 10 || now >= 240.0 {")
s=s.replace("        let counted: Vec<f64>", """        let run = start.elapsed().as_secs_f64();
        println!("TO_TEN {case} {run:.6}");
        let counted: Vec<f64>""")
s=s.replace("seen.len() > 2 && counters.opened", "seen.len() == 10 && counters.opened")
p.write_text(s)
