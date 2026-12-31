from pathlib import Path
import sys
p=Path("crates/bae-aex/src/effect.rs")
s=p.read_text()
a="runner.render_in_place(params.seed, now, &values, frame, &meta, &comp, &context)"
assert a in s
s=s.replace(a,'''if self.def.match_name == "TEST CopyRace" {
                    assert_eq!(layout.input.len(),layout.output.len());
                    // Test copy effect. The two ranges are disjoint in this frame, and the runner is idle.
                    unsafe { std::ptr::copy_nonoverlapping(frame_memory.ptr.add(layout.input.start),
                         frame_memory.ptr.add(layout.output.start),layout.input.len()) };
                    eprintln!("copied {:?} via {} id {}",std::thread::current().name(),runner.pid(),frame_memory.id);
                    Ok(())
                } else if self.def.match_name=="TEST CancelRace" { Err(RunnerError::Abandoned) }
                else {'''+a+'}',1)
a="self.note_own(ctx.gpu, params, (steps[1], steps[2]));"
assert s.count(a)==1,s.count(a)
s=s.replace(a,'''if self.def.match_name=="TEST CopyRace" && std::thread::current().name()==Some("red") {
            RED_DONE.store(true, std::sync::atomic::Ordering::Release);
            std::thread::sleep(Duration::from_millis(20));
        }
        '''+a)
a='#[cfg(test)]\nmod tests {'
assert a in s
s=s.replace(a,'''static RED_DONE: std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
'''+a+Path(sys.argv[1]).read_text())
p.write_text(s)
