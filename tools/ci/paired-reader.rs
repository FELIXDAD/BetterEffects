// CI-only comparison of the two release helpers under the same test process.
#[test]
fn paired_reader_warm_path() {
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let plugin = install(dir.path(), "aeio_reader", true);
    let path = dir.path().join("warm.b3f");
    std::fs::write(&path, b"BAE3red!grn!blu!").unwrap();
    let mut readers = ["base", "fixed"].map(|v| {
        let program = Path::new(&std::env::var_os("BUILD_PAIR").unwrap())
            .join(v)
            .join("bae-aex-runner.exe");
        let mut runner = Runner::start_for(&program, &plugin).unwrap();
        let formats = runner.file_formats(&plugin).unwrap();
        let (id, info) = runner.open_file(&formats[0], &path).unwrap();
        (runner, id, info)
    });
    let at = |i| FileTime {
        start: (i, 24),
        duration: (1024, 24576),
    };
    assert_eq!(readers[0].2, readers[1].2);
    for i in [0, 2, 1] {
        let mut pixels = Vec::new();
        for (runner, id, info) in &mut readers {
            let frame = runner.read_file_frame(*id, *info, at(i)).unwrap();
            let rows: Vec<_> = frame
                .chunks_exact(Depth::Eight.row_bytes(65))
                .flat_map(|r| r[..65 * 4].iter().copied())
                .collect();
            assert_eq!(rows.len(), 65 * 33 * 4);
            pixels.push(rows);
        }
        assert_eq!(pixels[0], pixels[1]);
    }
    const BLOCKS: usize = 60;
    const N: usize = 90;
    let mut sample = [0f64; 3];
    for (r, v) in sample.iter_mut().enumerate() {
        let mut totals = [0u128; 2];
        for i in 0..BLOCKS {
            for j in 0..2 {
                let b = (i + j + r) % 2;
                let (runner, id, info) = &mut readers[b];
                let t = Instant::now();
                for k in 0..N {
                    let frame = runner
                        .read_file_frame(*id, *info, at((k % 3) as i32))
                        .unwrap();
                    std::hint::black_box(frame);
                }
                totals[b] += t.elapsed().as_nanos();
            }
        }
        let ns = totals.map(|t| t as f64 / (BLOCKS * N) as f64);
        *v = 100. * (ns[1] / ns[0] - 1.);
        println!(
            "round {} for {} frames base_ns={:.3} fixed_ns={:.3} percent={:+.3}",
            r + 1,
            BLOCKS * N,
            ns[0],
            ns[1],
            v
        );
    }
    sample.sort_by(f64::total_cmp);
    println!("paired median percent {:+.3}", sample[1]);
    for (mut runner, id, _) in readers {
        runner.close_file(id).unwrap();
    }
}
