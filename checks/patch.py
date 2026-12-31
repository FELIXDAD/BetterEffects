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
m='crates/bae-model/src/'
around(m+'project.rs','container::read(path).map_err(|e| e.of(path))?', 'read_container','fn open_inner(')
around(m+'project.rs','Stage::from_sublayers(sublayers)?','assemble','fn open_inner(')
p=m+'sublayer.rs'
around(p,'layer.doc.import(bytes)?','loro_import','pub fn from_snapshot(')
edit(p,'layer.rebuild();','''let _probe_start = std::time::Instant::now();
        layer.rebuild();
        eprintln!("PART rebuild ms={:.3} keys={} key_bytes={} key_thread_ms={:.3} snapshot_bytes={}",_probe_start.elapsed().as_secs_f64()*1000.,PROBE_K.swap(0,std::sync::atomic::Ordering::Relaxed),PROBE_B.swap(0,std::sync::atomic::Ordering::Relaxed),PROBE_T.swap(0,std::sync::atomic::Ordering::Relaxed) as f64/1e6,bytes.len());''','pub fn from_snapshot(')
edit(p,'Some((Time(time.parse().ok()?), from_json(key)?))','''let t=std::time::Instant::now();
    let result=Some((Time(time.parse().ok()?), from_json(key)?));
    PROBE_K.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
    PROBE_B.fetch_add(key.len() as u64,std::sync::atomic::Ordering::Relaxed);
    PROBE_T.fetch_add(t.elapsed().as_nanos() as u64,std::sync::atomic::Ordering::Relaxed);
    result''')
with Path(p).open('a') as f:
 for k in 'KBT':
    f.write('\nstatic PROBE_'+k+':std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);\n')
edit(p,'let stored = stored::containers(&self.doc);','''let _spec_start=std::time::Instant::now();
        let stored = stored::containers(&self.doc);''','fn rebuild(')
edit(p,'let mut specs = stored::read_specs(stored, || self.read_order());','''let mut specs = stored::read_specs(stored, || self.read_order());
        if _spec_start.elapsed().as_millis()>2 { eprintln!("PART specs ms={:.3} parallel_eligible={}",_spec_start.elapsed().as_secs_f64()*1000.,specs.is_some()); }''','fn rebuild(')
edit(p,'encode_in_steps(doc);','''let _step=std::time::Instant::now();
        encode_in_steps(doc);
        let _encoded=_step.elapsed();''','pub fn export_in_steps(')
edit(p,'return Ok(done);','''if done.0.len()>1024*1024 {eprintln!("PART snapshot ms={:.3} flush_ms={:.3} bytes={}",_step.elapsed().as_secs_f64()*1000.,_encoded.as_secs_f64()*1000.,done.0.len());}
            return Ok(done);''','pub fn export_in_steps(')
edit(m+'project/contents.rs','let (bytes, version) = export(doc, theirs)?;\n                    put(&name, &bytes)?;','''let _begin=std::time::Instant::now();
                    let (bytes, version) = export(doc, theirs)?;
                    let _write=std::time::Instant::now();
                    put(&name, &bytes)?;
                    if bytes.len()>1024*1024 {eprintln!("PART pack export_ms={:.3} put_ms={:.3} bytes={} other={}",(_write-_begin).as_secs_f64()*1000.,_write.elapsed().as_secs_f64()*1000.,bytes.len(),theirs.is_some());}''')
p='crates/bae-host/src/aep.rs'
for expr,label in [
 ('std::fs::read(path).with_context(context)?','ae_io'),
 ('bae_interop_ae::read_project_bytes(path, &bytes).with_context(context)?','ae_parse'),
 ('bae_interop_ae::open_document_into(&input, path, &mut project.stage, effects)\n        .with_context(context)?','ae_model'),
 ('export::export(&project.stage, &Default::default())','ae_export'),
 ('ViewState::in_ae(&bytes, &project.stage)','ae_view'),
 ('aep::FoundFootage::of(&input, &model)','ae_found')]:
 around(p,expr,label,'pub fn load_ae(')
p='crates/bae-interop-ae/src/import.rs'
around(p,'plan_import(doc, file, stage, effects, &options)?','ae_plan','pub fn open_document_into(')
p='crates/bae-interop-ae/src/aep.rs'
around(p,'read_as_named(bytes, file_name, true)?','ae_read_named','pub fn read_aep(')
around(p,'path_names::restore(&mut doc, bytes)','ae_names','pub fn read_aep(')
around(p,'packet::restore(&mut doc, bytes)','ae_packet','pub fn read_aep(')

p=m+'sublayer.rs'
with Path(p).open('a') as f:f.write('\npub static PROBE_DONE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);\n')
with Path(m+'lib.rs').open('a') as f:f.write('\npub use sublayer::PROBE_DONE;\n')
edit(p,'.spawn(move || encode_in_steps(&doc));','''.spawn(move || {let t=std::time::Instant::now();encode_in_steps(&doc);eprintln!("PART ahead ms={:.3}",t.elapsed().as_secs_f64()*1000.);PROBE_DONE.store(true,std::sync::atomic::Ordering::Release);});''')
def mark(name):
 return '''eprintln!("MEM '''+name+''' {}",std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l|l.starts_with("VmRSS:")).unwrap());'''
edit(p,'let mut layer = Sublayer::new(id);',mark("before_import")+'let mut layer = Sublayer::new(id);','pub fn from_snapshot(')
edit(p,'layer.rebuild();',mark("after_import")+'layer.rebuild();'+mark("after_rebuild"),'pub fn from_snapshot(')
edit(m+'project/container.rs','let large = bytes.len() as u64', '''if bytes.len()>64<<20 && std::env::var("CASE").as_deref()==Ok("generate") {
            for level in [1,2,3] {
                let t=std::time::Instant::now();
                let mut n=0;
                let mut count=0;
                for data in bytes.chunks(2<<20).step_by((bytes.len()/(128<<20)).max(1)){
                    let mut z=flate2::write::DeflateEncoder::new(Vec::new(),flate2::Compression::new(level));
                    z.write_all(data).unwrap();
                    n+=z.finish().unwrap().len();
                    count+=data.len();
                }
                eprintln!("LEVEL {level} input={count} output={n} ms={:.2}", t.elapsed().as_secs_f64()*1000.);
            }
        }
        let large = bytes.len() as u64''','fn write_data(')
