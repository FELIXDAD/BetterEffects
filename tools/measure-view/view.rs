use bae_model::{AuthorId, Op, PrimPath, Stage, project::Project};
use bae_sync::{History, Line};
use std::io::Write;
use std::time::{Duration, Instant};
fn report(label: &str) {
    bae_model::sublayer_measure(label);
}
fn dump(stage: &Stage) -> String {
    struct Sink(blake3::Hasher);
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut out = std::io::BufWriter::new(Sink(blake3::Hasher::new()));
    for (index, layer) in stage.sublayers().enumerate() {
        serde_json::to_writer(
            &mut out,
            &(index, layer.id(), layer.children(&PrimPath::root())),
        )
        .unwrap();
        writeln!(out).unwrap();
        let mut paths = layer.paths().collect::<Vec<_>>();
        paths.sort_unstable();
        for path in paths {
            serde_json::to_writer(
                &mut out,
                &(index, path, layer.children(path), layer.spec(path).unwrap()),
            )
            .unwrap();
            writeln!(out).unwrap();
        }
    }
    out.flush().unwrap();
    out.get_ref().0.finalize().to_string()
}
#[test]
fn view_peak() {
    let case = std::env::var("CASE").unwrap();
    let mut stage = Project::open(std::env::var("SEED").unwrap()).unwrap().stage;
    let mut h = History::new();
    let author = AuthorId::new("user:reader").unwrap();
    let mut versions = Vec::new();
    let mut first = None;
    report("open");
    for i in 0..3 {
        let cp = h
            .create_checkpoint(&Line::Main, &stage, &author, &format!("probe-{i}"), "")
            .unwrap();
        first.get_or_insert(cp.id);
        versions.push(cp.version);
        if case == "past" || case == "distinct-panel" {
            stage
                .transact(&author, "marker", |tx| {
                    tx.apply(Op::SetMeta {
                        key: "mark".into(),
                        value: Some(format!("later-{i}")),
                    })
                })
                .unwrap();
        }
    }
    let start = Instant::now();
    for layer in stage.sublayers() {
        let doc = layer.doc();
        let store = doc.inner().oplog().lock().change_store().clone();
        let mut size = 0usize;
        for span in doc
            .shallow_since_vv()
            .to_vv()
            .get_missing_span(&doc.oplog_vv())
        {
            let mut at = span.counter.start;
            while at < span.counter.end {
                let (next, n) = store
                    .update_block_hint(
                        bae_model::loro::ID::new(span.peer, at),
                        span.counter.end,
                        usize::MAX,
                        false,
                    )
                    .unwrap();
                size += n;
                at = next;
            }
        }
        println!("HINT bytes={size} elapsed={:?}", start.elapsed());
    }
    report("ready");
    if case.ends_with("panel") {
        if case == "protected-panel" {
            versions.clear();
        }
        bae_sync::history::prepare_past_layers(&stage, &versions);
        let end = Instant::now() + Duration::from_secs(180);
        while bae_sync::history::ready_count()
            < versions
                .iter()
                .collect::<Vec<_>>()
                .len()
                .min(if case == "distinct-panel" { 3 } else { 1 })
        {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(100));
        }
        report("prepared");
        bae_sync::history::prepare_past_layers(&stage, &[]);
        report("released");
    } else {
        let t = Instant::now();
        let view = h.view(&stage, &first.unwrap()).unwrap();
        println!("OPENED elapsed={:?}", t.elapsed());
        report("view");
        assert!(view.missing().is_empty());
        assert_eq!(view.stage().sublayers().next().unwrap().meta("mark"), None);
        println!("DUMP {}", dump(view.stage()));
        report("dump");
        drop(view);
        report("dropped");
    }
    std::hint::black_box(&stage);
}
