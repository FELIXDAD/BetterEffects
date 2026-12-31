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
