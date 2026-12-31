"""Inject elapsed-time probes in the disposable checkout only."""
from pathlib import Path
def mark(file, method, sections):
    p=Path(file)
    s=p.read_text()
    start=s.index(method)
    pos=s.index('{',start)+1
    code='''
        let mut last_probe = std::time::Instant::now();
        let mut probe = |name:&str| {
            let dt=last_probe.elapsed().as_micros();
            if dt>2000 { eprintln!("TRACE {} {}us",name,dt); }
            last_probe = std::time::Instant::now();
        };
    '''
    s=s[:pos]+code+s[pos:]
    pos+=len(code)
    for name,text in sections:
        pos=s.index(text,pos)
        code='probe("'+name+'");\n        '
        s=s[:pos]+code+s[pos:]
        pos+=len(code)
    assert pos < s.index("\n    }",start),method
    p.write_text(s)
mark('apps/bae/src/document.rs','pub fn pump_sync(',[
 ('layout','let was_clean'), ('clean','let events ='), ('observe','sharing.recovering &='),
 ('cache','let busy ='), ('connection','if outcome.errors'), ('confirm','if matches!(sharing.place'),
 ('presence','let first_came'), ('behind','if first_came'), ('merge','let refreshed'),
 ('refresh','let mut merge ='), ('conflicts','let arrived ='),('twins','self.update_clean_point'),
 ('clean_point','self.record_readers'), ('readers','self.follow_file')])
mark('crates/bae-sync/src/conflicts.rs','fn record_local(',[
 ('peer','let start = match'),('last_change','if start >= end'),
 ('change','let len = i32::'), ('frontiers','(c.id.counter.saturating_add'),
 ('walk','at = upto;')])
mark('crates/bae-sync/src/session.rs','fn exchange(',[
 ('hello','let mut incoming ='),('receive','let whole ='),('import','if docs.offline_fork'),
 ('snapshot','hello?;'),('presence_send','let send_due ='),('send_missing','Ok(())')])
mark('crates/bae-sync/src/session.rs','fn send_updates(',[
 ('source','let mut baseline ='), ('exporter','let next ='),('encode','let mut reported_by_folder'),
 ('send','if let Err(')])
mark('crates/bae-sync/src/batches.rs','pub fn next(',[
 ('prefix','let spans = self.from'),('export_ranges','let msg = Message::Updates'),
 ('decode','self.from = self.ends.pop()')])

p=Path("crates/bae-sync/src/conflicts.rs")
s=p.read_text().replace("let past = tip_base(doc, &version, &c)",'let tip = tip_base(doc, &version, &c); eprintln!("TRACE local_tip {}",tip.is_some()); let past = tip')
p.write_text(s)
