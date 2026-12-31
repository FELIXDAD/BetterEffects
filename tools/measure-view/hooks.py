from pathlib import Path
import shutil
model=Path('crates/bae-model/src')
sync=Path('crates/bae-sync')
shutil.copyfile('tools/measure-view/view.rs',sync/'tests/view_peak.rs')
with (model/'lib.rs').open('a') as f:f.write('''
pub fn sublayer_measure(tag:&str) {
    let status=std::fs::read_to_string("/proc/self/status").unwrap();
    let kb=|key:&str|status.lines().find(|line|line.starts_with(key)).unwrap().split_whitespace().nth(1).unwrap();
    eprintln!("RSS {tag} resident={} peak={}",kb("VmRSS:"),kb("VmHWM:"));
}
''')
p=model/'sublayer.rs'
s=p.read_text()
s=s.replace('        layer.doc.import(bytes)?;\n        layer.rebuild();','''        layer.doc.import(bytes)?;
        crate::sublayer_measure("import");
        layer.rebuild();
        crate::sublayer_measure("rebuild");''')
s=s.replace('        Self::from_snapshot(id, &bytes)','''        crate::sublayer_measure("snapshot_at");
        eprintln!("EXPORTED {}",bytes.len());
        Self::from_snapshot(id, &bytes)''',1)
p.write_text(s)
p=sync/'src/history.rs'
s=p.read_text()
old='''            LayerAt::Live(s) => Ok(Sublayer::from_snapshot(
                s.id().clone(),
                &s.export_snapshot()?,
            )?),'''
assert s.count(old)==1
p.write_text(s.replace(old,'''            LayerAt::Live(s) => {
                if std::env::var("CASE").as_deref()==Ok("mirror") {
                    return Ok(Sublayer::from_mirror(s.mirror()));
                }
                let bytes=s.export_snapshot()?;
                bae_model::sublayer_measure("snapshot");
                eprintln!("EXPORTED {}",bytes.len());
                Ok(Sublayer::from_snapshot(s.id().clone(),&bytes)?)
            }''').replace('                let copy = bae_model::copy_in_steps(&doc);','''                let copy = bae_model::copy_in_steps(&doc);
                bae_model::sublayer_measure("worker_copy");''')+'''
pub fn ready_count()->usize { prepared_list().iter().filter(|p|p.past.is_some()).count() }
''')
p=Path('vendor/loro-internal/src/encoding/shallow_snapshot.rs')
s=p.read_text()
i=s.index('pub(crate) fn encode_snapshot_at')
def hook(tag):
    return '''{
    let status=std::fs::read_to_string("/proc/self/status").unwrap();
    let kb=|key:&str|status.lines().find(|line|line.starts_with(key)).unwrap().split_whitespace().nth(1).unwrap();
    eprintln!("RSS '''+tag+''' resident={} peak={}",kb("VmRSS:"),kb("VmHWM:"));
    }
    '''
tail=s[i:]
for needle,tag in [('let result = \'block:', 'checkout'),('let state_kv = match prepare_snapshot_container_state', 'oplog'),('let bytes = state_kv.export();','state_kv'),('_encode_snapshot(', 'state_export'),('let restore_result =', 'encoded')]:
    assert needle in tail
    tail=tail.replace(needle,hook(tag)+needle,1)
p.write_text(s[:i]+tail)
