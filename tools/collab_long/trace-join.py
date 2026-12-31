"""Timings only in the first join job's temporary runner checkout."""
from pathlib import Path
p=Path("crates/bae-sync/src/session.rs")
s=p.read_text()
a=s.index("    fn exchange(")
b=s.index("    /// Answer every snapshot request",a)
body=s[a:b]
keys=['self.forget_what_may_fit(transport.max_update_size());','let hello = self.maybe_hello(docs, transport, now, out);','let received = self.receive(docs, transport, &mut incoming, now, out);','self.import(docs, budget, out);','self.forget_retired(docs, transport);','let mut answered = Ok(());','hello?;','let send_due = self','Ok(())\n    }']
for i, key in enumerate(keys):
    assert body.count(key)==1,key
    before='let t'+str(i)+'=std::time::Instant::now();'
    if i==len(keys)-1:
        labels=['limits','hello','receive','import','requests','snapshot','announce','updates']
        fields=','.join(f't{j+1}.duration_since(t{j}).as_micros()' for j in range(len(labels)))
        before+='if t8.duration_since(t0).as_millis()>=15 { eprintln!("PHASE {:?} '+ ' '.join(x+'={}' for x in labels)+' us",self.client(),'+fields+');}'
    body=body.replace(key,before+'\n        '+key)
p.write_text(s[:a]+body+s[b:])
p=Path("apps/bae/src/document.rs")
s=p.read_text()
key="let mut outcome = connection.pump(&mut docs);"
assert s.count(key)==1
p.write_text(s.replace(key,key+'\n        if began.elapsed().as_millis()>=15 { eprintln!("CONNECTION {:?} us={}",sharing.client,began.elapsed().as_micros());}'))
p=Path("apps/bae/src/document/endurance.rs")
s=p.read_text()
key="let dt = t.elapsed();\n            self.peak = self.peak.max(dt);"
assert s.count(key)==1
p.write_text(s.replace(key,key+'\n            if dt.as_millis()>=15 {eprintln!("PUMP artist{} us={}",i,dt.as_micros());}'))
