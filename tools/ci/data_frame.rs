
#[test]
fn ext_data_frame_time() {
    let mut wb = workbench();
    let ctx = crate::testing::ctx_with_fonts();
    for scene in ["idle", "keyboard"] {
        if scene == "keyboard" {
            wb.open_shortcut_editor();
        }
        let mut frame = || {
            std::hint::black_box(run_in(&ctx, &mut wb, Vec::new()));
        };
        for _ in 0..40 { frame(); }
        for sample in 1..=3 {
            let start = std::time::Instant::now();
            for _ in 0..200 { frame(); }
            let us = start.elapsed().as_secs_f64()*5000.0;
            eprintln!("DATA_FRAME {} {} {sample} {us:.3} us", std::env::var("CASE").unwrap(), scene);
        }
    }
}
