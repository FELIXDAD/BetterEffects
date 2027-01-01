    {
        use bae_model::{ModelError, Op, PrimPath, PrimType, Specifier, Value};
        let count = registry.get("plugin.org.example.studio.count").unwrap();
        let mut project = Stage::new();
        let path = PrimPath::new("/payload").unwrap();
        project.transact(&author, "Data", |tx| {
            tx.apply(Op::CreatePrim {
                path: path.clone(),
                specifier: Specifier::Def,
                prim_type: Some(PrimType::COMP),
                index: None,
            })?;
            for i in 1..=16u8 {
                tx.apply(Op::SetValue {
                    path: path.clone(),
                    attr: format!("state{i}"),
                    value: Some(Value::Bytes(vec![i; 64 << 20].into())),
                })?;
            }
            Ok::<_, ModelError>(())
        }).unwrap();
        let resident = || {
            let proc = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
            proc.lines().find(|line| line.starts_with("Rss:")).unwrap()
                .split_whitespace().nth(1).unwrap().parse::<i64>().unwrap()
        };
        let observed = project.query(|tx| count.run_json(tx, json!({}))).unwrap();
        for old in [true,false] {
            let before = resident();
            // Linux clear_refs=5 resets this process's peak RSS to its current RSS.
            let reset = std::fs::write("/proc/self/clear_refs", b"5").is_ok();
            let start = std::time::Instant::now();
            let out = if old {
                project.reading_copy().transact_guarded(&author, "Count", &|_| false, |tx|
                    count.run_json(tx, json!({}))).unwrap().0
            } else {
                project.query(|tx| count.run_json(tx, json!({}))).unwrap()
            };
            let micros = start.elapsed().as_micros();
            let after = resident();
            let hwm = std::fs::read_to_string("/proc/self/status").unwrap()
                .lines().find(|line| line.starts_with("VmHWM:")).unwrap()
                .split_whitespace().nth(1).unwrap().parse::<i64>().unwrap();
            assert_eq!(observed, out);
            eprintln!("QUERY_GIB old={old} payload=1073741824 us={micros} before_kib={before} after_kib={after} delta_kib={} reset={reset} hwm_kib={hwm}", after-before);
        }
    }
