from pathlib import Path
p=Path('crates/bae-model/src/sublayer.rs')
s=p.read_text()
a=s.index('    fn import_with(')
b=s.index('    /// Two people',a)
q=s[a:b]
for k,stmt in enumerate(['let imported = import(&self.doc);','drop(subscription);','let mut changes = match touched {','self.join_twins(&mut changes);','Ok(changes)']):
    assert q.count(stmt)==1
    before=f'let stamp{k}=std::time::Instant::now();'
    if k==4:
        before+='if stamp4.duration_since(stamp0).as_millis()>2 { eprintln!("SUB crdt={} callback={} mirror={} join={}",stamp1.duration_since(stamp0).as_micros(),stamp2.duration_since(stamp1).as_micros(),stamp3.duration_since(stamp2).as_micros(),stamp4.duration_since(stamp3).as_micros());}'
    q=q.replace(stmt,before+stmt)
p.write_text(s[:a]+q+s[b:])
p=Path("crates/bae-sync/src/session.rs")
s=p.read_text()
a=s.index("    fn import(&mut self, docs: &mut dyn DocSet")
b=s.index("    /// Send every document",a)
q=s[a:b].replace('let retired = docs.retired(&doc);','let t0=Instant::now();let retired = docs.retired(&doc);').replace('let left = budget.map(', 'let t1=Instant::now();let left = budget.map(').replace('let began = Instant::now();','let t2=Instant::now();let size:usize=batch.iter().map(|(_,b)|b.len()).sum();let began = Instant::now();').replace('            if let (Some(budget), Some(aimed))','''            if t0.elapsed().as_millis()>12{
                eprintln!("IMPORT peer={:?} doc={doc} budget={budget:?} size={size} taken={taken} whole={whole} ready={} version={} pack={} crdt={}",self.client(),self.arrived.len(),t1.duration_since(t0).as_micros(),t2.duration_since(t1).as_micros(),began.elapsed().as_micros());
            }
            if let (Some(budget), Some(aimed))''')
p.write_text(s[:a]+q+s[b:])
