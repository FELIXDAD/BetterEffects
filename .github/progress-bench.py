from pathlib import Path
src=Path('crates/bae-aex-runner')
example=src/'examples/window_answers.rs'
s=example.read_text()
a=s.index("                for expected in [")
b=s.index('                eprintln!("analysis cancelled',a)
s=s[:a]+'''                if create(title.as_ptr(), ptr::null(), 0, &mut handle) != 0 { return; }
                let update = s.PF_AppProgressDialogUpdate.unwrap();
                let start = Instant::now();
                for line in 0..100_000 {
                    if update(handle, line, 100_000) != 0 { return; }
                }
                let elapsed = start.elapsed().as_secs_f64()*1000.0;
                let path = std::env::var_os("BAE_UPDATE_TIMES").unwrap();
                std::fs::write(path,format!("{elapsed:.4} ms for 100000 Update calls\\n")).unwrap();
                if s.PF_DisposeAppProgressDialog.unwrap()(handle) != 0 { return; }
''' +s[b:]
example.write_text(s.replace('use std::time::{Duration, Instant};','use std::time::Instant;'))
test=src/'tests/suites.rs'
s=test.read_text()
a=s.index('fn cancelling_an_analysis_leaves_no_window_and_the_next_frame_works()')
b=s.index('    let folder',a)
s=s[:a]+'''fn updates_across_the_runner_pipe() {
    use bae_aex_host::windows;
'''+s[b:]
a=s.index('    // Updates at the same percentage')
b=s.index('    assert!(windows::work().is_none());',a)
s=s[:a]+'''    assert_eq!(draw(&mut runner).unwrap(), input);
''' +s[b:]
test.write_text(s)
