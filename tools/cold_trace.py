from pathlib import Path
p=Path('crates/bae-model/src/sublayer.rs')
s=p.read_text().replace('    pub fn merge_ahead(&self) {','    pub fn probe_prepare(&self) { prepare_to_merge(&self.doc); }\n    pub fn merge_ahead(&self) {')
p.write_text(s)
root=Path('vendor/loro-internal/src')
for file,names in [
 ('oplog/loro_dag.rs',['try_ensure_vv_for','ensure_lazy_load_node','try_frontiers_to_vv','handle_new_change']),
 ('loro.rs',['import_batch_detailed_with_history_mode','import_blobs_as_batch','import_without_emitting','import_changes_and_apply_delta_to_state_if_needed']),
 ('oplog.rs',['insert_new_change']),
 ('diff_calc.rs',['calc_diff_internal'])]:
    p=root/file
    s=p.read_text()
    for name in names:
        start=s.index('fn '+name+'(')
        pos=s.index('{',start)+1
        s=s[:pos]+'''
        struct Probe(std::time::Instant);
        impl Drop for Probe {
            fn drop(&mut self){
                let elapsed=self.0.elapsed().as_micros();
                if elapsed>20000 { eprintln!("TRACE METHOD {}us",elapsed);
                    if elapsed>200000 {eprintln!("{}",std::backtrace::Backtrace::force_capture());}
                }
            }
        }
        let _probe=Probe(std::time::Instant::now());
'''.replace('METHOD',name)+s[pos:]
    p.write_text(s)
