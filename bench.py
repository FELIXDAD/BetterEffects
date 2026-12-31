from pathlib import Path
import sys
p=Path("crates/bae-aex/src/effect.rs")
s=p.read_text()
a="            let kept = held.is_some();"
assert a in s
s=s.replace(a,a+'''
            if self.def.match_name == "TEST CopyRace" {
                use std::sync::atomic::Ordering::Relaxed;
                let id=LAST.swap(frame_memory.id,Relaxed);
                SWAPS.fetch_add(usize::from(id!=0 && id!=frame_memory.id),Relaxed);
                SKIPS.fetch_add(usize::from(kept),Relaxed);
                CALLS.fetch_add(1,Relaxed);
                PEAK.fetch_max(runner.frame_memory_len(),Relaxed);
                if w<1000 { std::thread::sleep(Duration::from_millis(40)); }
            }
''',1)
idx=s.index('                    eprintln!("copied')
s=s[:idx]+s[s.index('\n',idx):]
a='#[cfg(test)]\nmod tests {'
s=s.replace(a,''.join('static '+x+':std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);\n' for x in ('CALLS','SWAPS','SKIPS','PEAK'))+'static LAST:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);\n'+a+Path(sys.argv[1]).read_text())
p.write_text(s)
