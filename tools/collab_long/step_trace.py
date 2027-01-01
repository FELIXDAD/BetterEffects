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
            if dt>2000 || matches!(name, "exporter" | "prefix" | "export_ranges" | "send" | "encode") { eprintln!("TRACE {} {}us",name,dt); }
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
p=Path('crates/bae-sync/src/exporter.rs')
s=p.read_text().replace('let doc = source.clone();','let queued=std::time::Instant::now(); let doc = source.clone();').replace('let msg = job.next(','''let export_at=std::time::Instant::now();
                let wait=queued.elapsed().as_micros();
                let msg = job.next(''').replace('let _ = tx.send((job, msg))','''eprintln!("TRACE WORKER key={:?} queue_us={} run_us={}",name,wait,export_at.elapsed().as_micros());
                let _ = tx.send((job, msg))''').replace('return Poll::Ready(result);','eprintln!("TRACE DEQUEUE {:?}",key); return Poll::Ready(result);').replace('&& hot_edit(source, known, local)\n        {','&& hot_edit(source, known, local)\n        { eprintln!("TRACE INLINE {:?}",key);')
s=s.replace('self.pending = Some(Pending {','eprintln!("TRACE SUBMIT {:?} enqueue_us={}",key,queued.elapsed().as_micros()); self.pending = Some(Pending {')
p.write_text(s)
p=Path("crates/bae-sync/src/batches.rs")
s=p.read_text().replace("let store = source.inner().oplog().lock().change_store().clone();",'''let tic=std::time::Instant::now();
    let store = source.inner().oplog().lock().change_store().clone();
    eprintln!("TRACE LOCK {}us",tic.elapsed().as_micros());''')
p.write_text(s)
p=Path("crates/bae-sync/src/session.rs")
s=p.read_text().replace("let mut reported_by_folder = false;",'eprintln!("TRACE BACKLOG {} before",transport.backlog()); let mut reported_by_folder = false;')
p.write_text(s)

p=Path("crates/bae-sync/src/session.rs")
s=p.read_text().replace("match self.exporter.poll(", "let polled = std::time::Instant::now(); match self.exporter.poll(").replace("std::task::Poll::Pending => {", 'std::task::Poll::Pending => { eprintln!("TRACE PENDING poll_us={}",polled.elapsed().as_micros());')
p.write_text(s)
