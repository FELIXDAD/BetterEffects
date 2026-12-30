
#[test]
fn measure_feedback_background_steps() {
    use std::{sync::Arc, time::Instant};

    let dir = std::path::PathBuf::from(std::env::var_os("FEEDBACK_DIR").unwrap());
    let mut doc = Document::new(None);
    doc.open(&dir.join("Scene.bae")).unwrap();
    doc.save_on_worker(Arc::new(|| {}));
    let start = Instant::now();
    let job = doc.copy_job();
    let copy = dir.join("Snapshot.bae");
    let writer = std::thread::spawn(move || job.write(&copy));
    eprintln!("SAVE autosave job {:?}", start.elapsed());
    writer.join().unwrap().unwrap();
    eprintln!("SAVE autosave total {:?}", start.elapsed());
    for file in ["NativeAs.bae", "ExportAs.aep"] {
        let start = Instant::now();
        doc.save_as(&dir.join(file)).unwrap();
        let mut worst = start.elapsed();
        eprintln!("SAVE {file} dispatch {worst:?}");
        while doc.is_saving() {
            let frame = Instant::now();
            doc.pump_sync();
            let done = doc.poll_save();
            drop(doc.crash_snapshot());
            let _ = doc.is_dirty();
            worst = worst.max(frame.elapsed());
            if let Some(done) = done {
                done.result.unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        eprintln!("SAVE {file} worst frame {worst:?} total {:?}", start.elapsed());
    }
}
