"""Temporary wall/CPU spans. No changes to the protocol, storage or scheduling."""
import re
from pathlib import Path
shell=Path('apps/bae/src')
sync=Path('crates/bae-sync/src')
model=Path('crates/bae-model/src')
loro=Path('vendor/loro-internal/src')
meter='''
#[doc(hidden)]
pub mod measure_join {
    pub fn now()->u128 {std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros()}
    pub fn cpu()->u64 {std::fs::read_to_string("/proc/thread-self/schedstat").unwrap().split_whitespace().next().unwrap().parse::<u64>().unwrap()/1000}
    pub struct Span(u128,&'static str,bool);
    pub fn start(label:&'static str,force:bool)->Span {Span(now(),label,force)}
    impl Drop for Span {fn drop(&mut self){
        let end=now();let dt=end.saturating_sub(self.0);
        if dt>=1000||self.2 {
            let t=std::thread::current();
            eprintln!("JOIN {} {} {} {:?} {} {}",self.0,end,dt,t.id(),t.name().unwrap_or("-"),self.1);
        }
    }}
}
'''
for p in [loro/'lib.rs',model/'lib.rs']:
    with p.open('a') as f:f.write(meter)
def replace(p,a,b):
    s=p.read_text()
    assert s.count(a)==1,(p,a,s.count(a))
    p.write_text(s.replace(a,b))
def spans(p,labels,force=''):
    s=p.read_text()
    parent='crate' if p.parent in (loro,model) else 'bae_model'
    for label in labels.split():
        rg=r'(?m)^    (?:pub(?:\((?:crate|super)\))? )?fn '+label+r'\s*\([^{};]*?\)[^{};]*?\{|^(?:pub(?:\(crate\))? )?fn '+label+r'\s*\([^{};]*?\)[^{};]*?\{'
        def hook(m):
            name=f'{p.stem}.{label}'
            f=str(label in force.split()).lower()
            return m[0]+f'\n        let _join_trace={parent}::measure_join::start("{name}",{f});'
        s,n=re.subn(rg,hook,s)
        if not n: print('not found',p,label)
    p.write_text(s)
spans(shell/'document.rs','pump_sync poll_closing_links publish_layout publish_name record_placements unconfirmed_edits record_readers follow_file follow_shared_layout update_clean_point add_arriving_sublayers join_left_twins')
spans(shell/'document/retention.rs','record_readers')
spans(sync/'connection.rs','pump advance check_writable refresh take_notes show_notes')
spans(sync/'session.rs','pump exchange receive handle import send_snapshot send_updates send_missing send maybe_hello forget_retired is_caught_up behind unsynced','send_snapshot')
spans(sync/'docs.rs','export_updates export_snapshot version document import import_batch','export_snapshot')
spans(sync/'history.rs','export_updates export_snapshot version document import import_batch offline_fork','export_snapshot')
spans(sync/'exporter.rs','poll large')
spans(sync/'batches.rs','next exceeds prefix')
spans(sync/'dir.rs','send send_snapshot_of append compact repair_in_parts repair_from_doc start_log write_fresh write_fresh_with request_snapshot ask_for_snapshot poll recv release_deferred read_source read_back_own on_hello','send_snapshot_of start_log write_fresh compact append request_snapshot ask_for_snapshot')
spans(sync/'threaded.rs','send_snapshot_of send recv','send_snapshot_of')
spans(model/'sublayer.rs','encode_in_steps export_in_steps version export_snapshot export_updates import_batch import_with wait_for_edit','export_in_steps export_snapshot')
spans(loro/'loro.rs','export export_snapshot_aside oplog_vv state_frontiers oplog_frontiers try_state_vv is_shallow flush_for_export_step checkout','export_snapshot_aside')
replace(loro/'loro.rs','let (oplog_kv, state_kv, version) = {','let (oplog_kv, state_kv, version) = { let _share=crate::measure_join::start("loro.share_stores_locked",true);')
replace(sync/'dir.rs','fn send(&mut self, msg: Message) -> Result<(), SyncError> {','''fn send(&mut self, msg: Message) -> Result<(), SyncError> {
        match &msg{
            Message::Snapshot {doc,data,..}|Message::Updates{doc,data,..}=>{
            eprintln!("DIR {} {:?} client={} {} doc={:?} bytes={} own_len={:?} awaited={}",bae_model::measure_join::now(),std::thread::current().id(),self.client,if matches!(&msg,Message::Snapshot{..}){"snapshot"}else{"updates"},doc,data.len(),self.own.get(doc).map(|o|o.len),self.awaited.contains(doc));
            }
            _=>{}
        }''')
replace(sync/'dir.rs','fn ask_for_snapshot(&mut self, doc: &DocKey, size: u64) {','''fn ask_for_snapshot(&mut self, doc: &DocKey, size: u64) {
        eprintln!("ASK {} {:?} client={} doc={:?} size={}",bae_model::measure_join::now(),std::thread::current().id(),self.client,doc,size);''')
replace(sync/'threaded.rs','match bae_model::export_in_steps(&source) {','match {let _encode = bae_model::measure_join::start("threaded.encode_snapshot",true);bae_model::export_in_steps(&source)} {')
p=shell/'document/endurance.rs'
replace(p,'let t = Instant::now();\n            d.poll_closing_links();','''let cpu=bae_model::measure_join::cpu();
            let start=bae_model::measure_join::now();
            let t = Instant::now();
            d.poll_closing_links();''')
replace(p,'self.peak = self.peak.max(dt);','''if dt.as_millis()>=1 {eprintln!("UI {} {} {} {:?} artist{} cpu_us={}",start,bae_model::measure_join::now(),dt.as_micros(),std::thread::current().id(),i,bae_model::measure_join::cpu().saturating_sub(cpu));}
            self.peak = self.peak.max(dt);''')
replace(p,'r.stats("joined");','''r.stats("joined");
    let late=r.peak>Duration::from_millis(100)||r.join_peak>Duration::from_millis(100);
    eprintln!("GATE ui_max_us={} limit_us=100000 late={}",r.peak.max(r.join_peak).as_micros(),late);''')
replace(p,'if full() && net::shaped() {','''assert!(!late,"UI_LIMIT_EXCEEDED");
    if full() && net::shaped() {''')

# Identify the holder and waiter by an opaque per-run lock ID. Log from
# the debug guard after the underlying mutex has already been released.
p=loro/'lock.rs'
replace(p, '    last: LockInfo,','''    last: LockInfo,
    #[cfg(debug_assertions)]
    join_timing:(u128,u128),''')
replace(p, '            let guard = self.acquire();\n            self.mark_holder();\n            *v.lock() = this;', '''            let _waiting = crate::measure_join::now();
            let guard = self.acquire();
            let _acquired = crate::measure_join::now();
            self.mark_holder();
            *v.lock() = this;''')
replace(p, '                    last,\n                },','''                    last,
                    join_timing:(_waiting,_acquired),
                },''')
replace(p, '        *cur.lock() = self.last;', '''        *cur.lock() = self.last;
        let done=crate::measure_join::now();
        let (wait,got)=self.join_timing;
        if done.saturating_sub(wait)>3000 {
            use std::hash::{Hash as _,Hasher as _};
            let mut opaque=std::collections::hash_map::DefaultHasher::new();
            std::ptr::from_ref(self.inner).hash(&mut opaque);
            let id=opaque.finish();
            let call=self.this.caller_location.unwrap();
            let thread=std::thread::current();
            let site=call.file().rsplit('/').next().unwrap();
            eprintln!("MUTEX {} {} {} {:?} {} {} {} {}:{}",wait,got,done,thread.id(),thread.name().unwrap_or("-"),self.inner.kind,id,site,call.line());
        }''')
