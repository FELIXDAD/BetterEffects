from pathlib import Path
src=Path('crates/bae-sync/src')
service=Path('services/bae-hub/src')
def once(p,key,val):
    p=Path(p)
    s=p.read_text()
    assert key in s,(p,key)
    p.write_text(s.replace(key,val,1))
def after(p,key,val):once(p,key,key+'\n'+val)
def before(p,key,val):once(p,key,val+'\n'+key)
with Path('services/bae-hub/tests/connection.rs').open('a') as f:f.write('\n'+Path('tools/slow-peer.rs').read_text())
after(src/'connection.rs','fn lost(&mut self, e: SyncError, now: Instant) {','eprintln!("LOST {:?} {:?} {e:?}",now,self.config.client);')
after(src/'docs.rs','                d.import(data)?;', 'eprintln!("HUB_IMPORT {:?} n={} VV={:?} pending={:?}",std::time::Instant::now(),data.len(),d.oplog_vv(),d.import_batch_detailed(&[])?.status.pending);')
after(src/'threaded.rs','let mut notes = NotesCopier { seen: 0 };','let mut shape=false;')
after(src/'threaded.rs','        for m in outgoing {','''
            if let Out::Msg(msg,_) = &m {
                if let Message::Hello { client, .. }=msg { shape=client.as_str()=="alice"; }
                if shape {
                    let bytes=msg.encoded_len();
                    eprintln!("UPLOAD {:?} bytes={bytes}",std::time::Instant::now());
                    if bytes>10000 {
                        static CUT:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(true);
                        if CUT.swap(false,Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(100));
                            let _=in_tx.send(Err(SyncError::Closed));on_receive();return;
                        }
                        let rate=if std::env::var_os("FAST").is_some(){14_000_000.}else{6_000_000.};
                        std::thread::sleep(Duration::from_secs_f64(bytes as f64/rate));
                    }
                }
            }''')
after(src/'threaded.rs','            let r = inner.recv();','if shape && let Ok(Some(ref m))=r {eprintln!("DOWNLOAD {:?} bytes={}",std::time::Instant::now(),m.encoded_len());}')
after(service/'link.rs','    fn send(&mut self, msg: Message) -> Result<(), SyncError> {','if let Message::Hello {seq,ack,..} = &msg { eprintln!("HUB_HELLO {:?} seq={seq} ack={ack:?} pending={}",std::time::Instant::now(), self.inner.backlog());}')
after(service/'project.rs','            self.log_skipped(out.errors, &peers);\n            for (handle, e) in out.disconnected {','eprintln!("DROP {:?} {handle:?} {e:?}",std::time::Instant::now());')
for name in ['relay.rs','session.rs']:
 p=src/name
 p.write_text(p.read_text().replace('hello_interval: Some(Duration::from_secs(5))','hello_interval: Some(Duration::from_millis(250))'))
after(src/'threaded.rs','        outgoing.extend(out_rx.try_iter());','if shape {eprintln!("BATCH {:?} n={}",std::time::Instant::now(),outgoing.len());}')
after(src/'threaded.rs','            let r = inner.recv();','''
            if let Ok(Some(ref m))=r {
                // Both directions use the same I/O thread. Pace before delivery too.
                if shape && m.encoded_len()>10000 {
                    std::thread::sleep(Duration::from_secs_f64(m.encoded_len() as f64/6_000_000.));
                } else if matches!(m,Message::Hello {..}) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }''')
before(src/'threaded.rs','        outgoing.extend(out_rx.try_iter());','''if let Some(Out::Msg(Message::Hello{client,..},_))=outgoing.first() && client.as_str()=="alice" && !shape {
            // Queue the three initial parts before draining (gap on resume).
            std::thread::sleep(Duration::from_millis(155));
        }''')
after(src/'hub.rs','        let written = self.ws.get_ref().written;', '''if self.unsent>500000 && written!=self.written{ eprintln!("WRITE {:?} new={} remaining={} drained={}", std::time::Instant::now(), written-self.written,self.unsent,drained); }''')
