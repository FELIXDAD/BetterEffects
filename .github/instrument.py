from pathlib import Path
p=Path("crates/bae-effects/src/categories/generate/strokes/contour.rs")
s=p.read_text()
a=s.index("        let mut pass = target")
b=s.index("\n",s.index("        gpu::dispatch",a))
s=s[:a]+'''        let profile = std::env::var_os("PROFILE_PATH").is_some();
        if profile {
            target.flush();
            target.gpu().wait_idle().unwrap();
        }
        let start = std::time::Instant::now();
'''+s[a:b]+'''
        drop(pass);
        if profile {
            target.flush();
            target.gpu().wait_idle().unwrap();
            eprintln!("PASS {name} {:.3}", start.elapsed().as_secs_f64()*1000.);
        }'''+s[b:]
p.write_text(s)
