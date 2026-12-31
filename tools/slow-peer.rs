#[test]
fn interrupted_writers() {
    fn append(app: &mut App, count: usize) {
        let doc=app.stage.document(&DocKey::sublayer(&SublayerId::root())).unwrap();
        let map=doc.get_map("diagnostics");
        let mut x=0x791234569u64;
        for i in 0..count {
            let mut chunk=vec![0u8;1_015_000];
            for v in chunk.chunks_exact_mut(8) {
                x^=x<<13; x^=x>>7; x^=x<<17;
                v.copy_from_slice(&x.to_le_bytes());
            }
            map.insert(&format!("{}-{i}",count),chunk).unwrap();
            doc.commit();
        }
    }
    let data=tempfile::tempdir().unwrap();
    let mut cfg=config(data.path());
    cfg.peer_timeout=Duration::from_secs(3);
    cfg.limits.stall_timeout=Duration::from_millis(1500);
    let hub=start(cfg);
    let base=base_snapshots();
    let mut b=App::join(hub.local_addr(),WRITE,"bob",&base);
    append(&mut b,if std::env::var_os("LIGHT").is_some(){1}else{26});
    let key=DocKey::sublayer(&SublayerId::root());
    wait("publish", LONG, || {b.pump(); b.conn.is_online() && !b.conn.status().unsynced});
    let mut cfg=conn_config("alice");
    cfg.hub_idle_timeout=Some(Duration::from_secs(1));
    cfg.hub_limits.stall_timeout=Duration::from_millis(1500);
    let mut a=App::join_with(hub.local_addr(),PROJECT,Some(WRITE),cfg,&base);
    append(&mut a,35);
    let mut end=a.stage.version(&key).unwrap();
    end.merge(&b.stage.version(&key).unwrap());
    eprintln!("GOAL {end:?}");
    let start=Instant::now();
    loop {
        a.pump();b.pump();
        if a.stage.version(&key)==Some(end.clone()) && b.stage.version(&key)==Some(end.clone()){break;}
        if a.conn.connect_attempts()>=4 || start.elapsed()>Duration::from_secs(22) {break;}
        std::thread::sleep(Duration::from_millis(3));
    }
    eprintln!("FINAL elapsed={:?} attempts={} a={:?} b={:?}",start.elapsed(),a.conn.connect_attempts(),a.stage.version(&key),b.stage.version(&key));
    assert_eq!(a.stage.version(&key),Some(end.clone()));
    assert_eq!(b.stage.version(&key),Some(end));
}
