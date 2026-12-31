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
around(p,'LoroDoc::from_snapshot_bytes(bytes)?','loro_import','pub(crate) fn from_snapshot_bytes(')
edit(p,'let mut layer = Self::with_document(id,','''let _start = std::time::Instant::now();
        let mut layer = Self::with_document(id,''','pub(crate) fn from_snapshot_bytes(')
edit(p,'layer.rebuild();','''let _rebuild=std::time::Instant::now();
        layer.rebuild();
        eprintln!("PART rebuild ms={:.3}",_rebuild.elapsed().as_secs_f64()*1000.);''','pub(crate) fn from_snapshot_bytes(')
edit(p,'encode_in_steps(doc);','''let _step=std::time::Instant::now();
        encode_in_steps(doc);
        let _encoded=_step.elapsed();''','pub fn export_in_steps(')
edit(p,'return Ok(done);','''if done.0.len()>1024*1024 {eprintln!("PART snapshot ms={:.3} flush_ms={:.3} bytes={}",_step.elapsed().as_secs_f64()*1000.,_encoded.as_secs_f64()*1000.,done.0.len());}
            return Ok(done);''','pub fn export_in_steps(')
edit(m+'project/contents.rs','let (bytes, version) = if theirs.is_none()', 'let _begin=std::time::Instant::now();let (bytes, version) = if theirs.is_none()')
edit(m+'project/contents.rs','put(&name, &bytes)?;','''let _write=std::time::Instant::now();put(&name, &bytes)?;
                    if bytes.len()>1024*1024 {eprintln!("PART pack export_ms={:.3} put_ms={:.3} bytes={} other={}",(_write-_begin).as_secs_f64()*1000.,_write.elapsed().as_secs_f64()*1000.,bytes.len(),theirs.is_some());}''','let (bytes, version) = if theirs.is_none()')
around(m+'project/container.rs','crate::durable::sync_file(&file).map_err(io_err(tmp))','fsync','pub(super) fn write_entries(')
around('vendor/loro-internal/src/loro.rs','encoding::export_fast_snapshot_parts(history, state)?','assemble_snapshot')
edit('vendor/loro-internal/src/loro.rs','let (history, state) = if parallel {','let _tables=std::time::Instant::now();let (history, state) = if parallel {')
edit('vendor/loro-internal/src/loro.rs','let bytes = {let _probe_start','eprintln!("TABLES parallel={parallel} ms={:.3}",_tables.elapsed().as_secs_f64()*1000.);let bytes = {let _probe_start')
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
edit(p,'let _start = std::time::Instant::now();',mark("before_import"),'pub(crate) fn from_snapshot_bytes(')
edit(p,'layer.rebuild();',mark("after_import")+'layer.rebuild();'+mark("after_rebuild"),'pub(crate) fn from_snapshot_bytes(')

edit(m+'project.rs','Sublayer::from_snapshot_bytes(id.clone(), bytes.into())?', '''if std::env::var("CASE").as_deref()==Ok("legacy") {
            Sublayer::from_snapshot(id.clone(), &bytes)?
        } else {
            Sublayer::from_snapshot_bytes(id.clone(), bytes.into())?
        }''','fn open_inner(')
edit(m+'project/deflate.rs','let (bytes, verified) = match cached {','''if cached.is_some(){ REUSED.fetch_add(1,Ordering::Relaxed); }
        let (bytes, verified) = match cached {''')
edit(m+'project/deflate.rs','Ok(total.sum())','''eprintln!("CHUNKS input={} count={} reused={} workers={}",input.len(),i,REUSED.swap(0,Ordering::Relaxed),workers);
    Ok(total.sum())''')
with Path(m+'project/deflate.rs').open('a') as f:f.write('\nstatic REUSED:std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);\n')
with Path(m+'project.rs').open('a') as f:f.write('\npub use container::probe_stored;\n')
with Path(m+'project/container.rs').open('a') as f:f.write('''
pub fn probe_stored(path:&Path, network:bool){
    let name="sublayers/root.loro";
    let mut x=19873u64;
    let bytes: Vec<u8>=(0..if network {80<<20}else{2<<20}).map(|_|{x^=x<<13;x^=x>>7;x^=x<<17;x as u8}).collect();
    if network {
        write(path,Entries{ source: None, drop:&|_| false, assets:&[], id:&new_id(),progress:None,cancel:None },|put|put(name,&bytes)).unwrap();
        let mut zip=ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        assert!(read_entry(&mut zip,name).unwrap().unwrap()==bytes);
        println!("SMB exact bytes={}",bytes.len());
        return;
    }
    for n in [64<<10,2<<20]{
        let data=&bytes[..n];
        for i in 0..3 {
            let mut found=Vec::new();
            for before in [i!=1,i==1]{
                let mut zip=ZipWriter::new(Out::New(fs::File::create(path).unwrap()));
                let t=std::time::Instant::now();
                if before {
                    let opts=SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(3));
                    zip.start_file(name,opts).unwrap();
                    zip.write_all(data).unwrap();
                } else {
                    write_data(&mut zip,path,|put|put(name,data),None).unwrap();
                }
                zip.finish().unwrap();
                let us=t.elapsed().as_micros();
                let bytes=fs::read(path).unwrap();
                let mut archive=ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
                let mut raw=Vec::new();archive.by_index_raw(0).unwrap().read_to_end(&mut raw).unwrap();
                println!("TINY n={n} i={i} before={before} us={us} size={}",bytes.len());
                found.push((raw,bytes.len()));
            }
            assert!(found[0]==found[1]);
        }
    }
}
''')
edit('apps/bae/src/document/huge.rs','"generate" => seed(&path, ae),','''"tiny" => bae_model::project::probe_stored(&path,false),
        "network" => bae_model::project::probe_stored(&path,true),
        "generate" => seed(&path, ae),''')
