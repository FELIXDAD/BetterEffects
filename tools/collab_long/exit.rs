#[test]
fn exit_after_sixty_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Close.bae");
    let source = PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join("Film.bae");
    std::fs::copy(&source, &path).unwrap();
    let note = Pending::in_file(dir.path().join("put-away.json"));
    let mut links = ClosingLinks {
        pending: note.clone(),
        ..Default::default()
    };
    let before = path.metadata().unwrap().len();
    assert!(before > 190_000_000);
    let close = Instant::now();
    links.compact_after_close(path.clone());
    links.put_away(path.clone(), HowToLeave::Keep);
    let elapsed = close.elapsed();
    let quit = Instant::now();
    links.take_put_away().wait();
    let waiting = quit.elapsed();
    eprintln!(
        "CLOSE bytes={before} return={elapsed:?} wait_for_exit={waiting:?} pending={}",
        note.read().len()
    );
    assert!(elapsed < Duration::from_secs(3) && waiting < Duration::from_secs(3));
    let mut next = ClosingLinks {
        pending: note.clone(),
        ..Default::default()
    };
    next.put_away_pending();
    while next.putting_away() {
        next.take_put_away_results();
        assert!(quit.elapsed() < Duration::from_secs(300));
        std::thread::sleep(Duration::from_millis(50));
    }
    let after = path.metadata().unwrap().len();
    eprintln!("RESUMED bytes={after} total={:?}", quit.elapsed());
    assert!(note.read().is_empty());
    assert!(after < before);
}
