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
shutil.copyfile(d/'fx.rs','crates/bae-effects/tests/perf019.rs')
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
add(base/'viewer/tests/continuity.rs',(d/'ruler.rs').read_text().replace('insert(gpu);','insert(gpu.clone());').replace('times.push(Instant::now());','if lap==0 && f%24==0 {pb.compare_frame(&gpu, &format!("ruler-{f}"));}\n                    times.push(Instant::now());'))
p=base/'tests/playback_sequence.rs'
s=p.read_text()
pair=(d/'sequence.txt').read_text()
s=s.replace('        if mode == Mode::Reverse {',pair.split('// RESULT')[0]+'\n        if mode == Mode::Reverse {',1)
s=s.replace('        worker.stop();',pair.split('// RESULT')[1]+'\n        worker.stop();',1)
s=s.replace('            slowest_poll =','            if shown == Some(0) && seen.is_empty() {worker.compare_frame(&gpu, &format!("sequence-{case}"));}\n            slowest_poll =',1)
s=s.replace("super::playback_4k::bench_gpu()","bae_gpu::testing::shared_context().unwrap()")
s=s.replace("[1; 2],", "if cfg!(windows) {[4;2]} else {[1;2]},")
s=s.replace('length.min(8.0)','length.min(6.0)').replace('300_i64 -','180_i64 -')
p.write_text(s)
add(base/'tests.rs','mod panel3653;')
shutil.copyfile(d/'panel.rs',base/'tests/panel3653.rs')
inject(Path('crates/bae-ui/src/dock.rs'), '    fn tab_rects(&self, ctx:', '    pub fn tab_rects(&self, ctx:')
p=Path("crates/bae-media/src/cache.rs")
inject(p,"mod tests {","pub(crate) mod tests {")
inject(p,"    fn picture(gpu:", "    pub(crate) fn picture(gpu:")
p=Path('crates/bae-media/src/memory.rs')
inject(p, 'mod tests {', 'mod tests {\n'+(d/'pressure.rs').read_text())
shutil.copyfile(d/'stack.rs','crates/bae-aex-runner/tests/stack_perf.rs')
shutil.copyfile(d/'probe.rs','crates/bae-aex-runner/tests/slot_perf.rs')
src=Path('crates/bae-aex/src/effect.rs')
lib=Path('crates/bae-aex/src/lib.rs')
add(lib,'#[allow(missing_docs)] pub static PROBE: std::sync::OnceLock<Vec<bae_render::GpuImage>> = std::sync::OnceLock::new();')
s=src.read_text()
i=s.index(".and_then(|d| ctx.effect_layer(&d).cloned());",s.index("for (param, t) in pre.times"))
i=s.index(";",i)
s=s[:i]+""".or_else(|| {
                    let ix=(t.seconds()*30.).round() as usize;
                    Some(crate::PROBE.get()?[ix].clone())
                })"""+s[i:]
i=s.index('            if written.clone().next().is_some()',s.index('    fn render_cpu('))
s=s[:i]+'''            if crate::PROBE.get().is_some(){
                let reused=times.iter().filter(|k|previous.holds(k)).count()+usize::from(kept);
                let dirty:usize=written.clone().map(|r|r.len()).sum();
                eprintln!("PHASE inputs={} reused={reused} bytes={dirty}",1+meta.len());
            }
'''+s[i:]
src.write_text(s)
p=Path('crates/bae-aex-runner/examples/takes_memory.rs')
s=p.read_text().replace('    take(megabytes.max(0) as usize * (1 << 20));','    if megabytes != 0 { take(megabytes.max(0) as usize * (1 << 20)); }')
needle='o.out_flags2 = ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as _;'
assert needle in s
s=s.replace(needle,needle+'''
            let mode=std::env::var("MODE").unwrap_or_default();
            if mode.ends_with("24") {
                o.out_flags=(ae::PF_OutFlag_WIDE_TIME_INPUT as u32 |
                    if mode=="write24" { ae::PF_OutFlag_I_WRITE_INPUT_BUFFER as u32 } else {0}) as _;
                o.out_flags2=(ae::PF_OutFlag2_SUPPORTS_THREADED_RENDERING as u32 |
                    ae::PF_OutFlag2_SUPPORTS_SMART_RENDER as u32) as _;
            }''')
start=s.index('        } else if cmd as u32 == ae::PF_Cmd_RENDER as u32 {')
s=s[:start]+'''        } else if cmd as u32 == ae::PF_Cmd_SMART_PRE_RENDER as u32 {
            let x = &*(_extra.cast::<ae::PF_PreRenderExtra>());
            for (id, t) in [(0,i.current_time),(1,i.current_time-i.time_step),(2,i.current_time+i.time_step)] {
                let mut r: ae::PF_CheckoutResult = std::mem::zeroed();
                let err=(*x.cb).checkout_layer.unwrap()(i.effect_ref,0,id,&(*x.input).output_request,
                    t,i.time_step,i.time_scale,&mut r);
                if err!=0 {return err;}
                if id==0 {
                    (*x.output).result_rect=r.result_rect;
                    (*x.output).max_result_rect=r.max_result_rect;
                }
            }
        } else if cmd as u32 == ae::PF_Cmd_SMART_RENDER as u32 {
            let x=&*(_extra.cast::<ae::PF_SmartRenderExtra>());
            let pixels=(*x.cb).checkout_layer_pixels.unwrap();
            let (mut current,mut prev,mut next,mut dst)=(std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut());
            if pixels(i.effect_ref,0,&mut current)!=0 || pixels(i.effect_ref,1,&mut prev)!=0 ||
               pixels(i.effect_ref,2,&mut next)!=0 || (*x.cb).checkout_output.unwrap()(i.effect_ref,&mut dst)!=0 ||
               [current,prev,next,dst].iter().any(|&p|p.is_null() || (*p).data.is_null()) ||
               [current,prev,next].iter().any(|&p|(*p).width!=(*dst).width || (*p).height!=(*dst).height) {return 512;}
            draw(&*current, &*dst, 0);
            let mutate=std::env::var("MODE").unwrap()=="write24";
            for y in 0..(*dst).height as usize {
                let row=|p:*mut ae::PF_LayerDef| (*p).data.cast::<u8>().add((*p).rowbytes as usize*y);
                let (a,b,c,d)=(row(prev),row(current),row(next),row(dst));
                for j in 0..(*dst).width as usize {
                    *d.add(j*4+1)=*a.add(j*4+1);
                    *d.add(j*4+3)=*c.add(j*4+3);
                    if mutate {
                        *b.add(j*4+2)^=0x7f;
                        *d.add(j*4+2)=*b.add(j*4+2);
                    }
                }
            }
            for id in 0..3 {(*x.cb).checkin_layer_pixels.unwrap()(i.effect_ref,id);}
'''+s[start:]
p.write_text(s)
p=Path('crates/bae-effects/build.rs')
inject(p,'    all.write("packages.deflate");','''    all.write("packages.deflate");
    let out = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join("generator.path");
    fs::write(out, std::env::current_exe().unwrap().to_string_lossy().as_bytes()).unwrap();''')
