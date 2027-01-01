#[test]
fn one_large_reconnect() {
    let path = PathBuf::from(std::env::var_os("SMB_ROOT").unwrap()).join("film.bae");
    let bytes = std::fs::copy(std::env::var_os("SEED").unwrap(), &path).unwrap();
    let mut r = Room::new(1);
    let at = Instant::now();
    r.start(0);
    let ready = |r: &Room| {
        let c = r.docs[0].sharing().unwrap().connection().unwrap();
        c.is_online() && c.folder_writes_finished() && c.link_notes().not_written.is_empty()
    };
    let mut edits = 0;
    while !ready(&r) || edits < 1 {
        r.pump();
        if ready(&r) && edits == 0 {
            make(&mut r.docs[0], "/ReconnectBefore", "Effect");
            edits += 1;
            r.pump();
        }
        assert!(at.elapsed().as_secs() < 500);
    }
    let before = mark(&r.docs[0]).0;
    r.stats("initial");
    let start = measure("offline");
    let cut = Instant::now();
    let connected = |r: &Room| r.docs[0].sharing().unwrap().connection().unwrap().is_online();
    while connected(&r) {
        r.pump();
        assert!(cut.elapsed().as_secs() < 150, "did not disconnect");
    }
    make(&mut r.docs[0], "/ReconnectAfter", "Effect");
    let updated = mark(&r.docs[0]).0;
    assert_ne!(before, updated);
    let rchar = || {
        let io = std::fs::read_to_string("/proc/self/io").unwrap();
        io.lines().next().unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap()
    };
    let read = rchar();
    let base = measure("restore");
    let restore = Instant::now();
    while !connected(&r) {
        r.pump();
        assert!(restore.elapsed().as_secs() < 400);
    }
    let elapsed = restore.elapsed().as_millis();
    let current = measure("stats");
    println!("RECONNECTED file_bytes={bytes} offline_ms={} online_ms={elapsed} down={} up={} process_rchar={} cuts={} closed={} attempts={}",
        cut.elapsed().as_millis()-elapsed, current[1]-base[1],current[0]-base[0], rchar()-read,start[7],start[8],
        r.docs[0].sharing().unwrap().connection().unwrap().connect_attempts());
    while !ready(&r) {
        r.pump();
        assert!(restore.elapsed().as_secs() < 440);
    }
    assert!(mark(&r.docs[0]).0.includes(&updated));
    let end = measure("stats");
    println!("LARGE_OK ms={} read_wire={} written_wire={} peak_us={}",
        restore.elapsed().as_millis(),end[1]-base[1],end[0]-base[0],r.peak.as_micros());
    assert!(current[1]-base[1] < bytes / 10);
}
