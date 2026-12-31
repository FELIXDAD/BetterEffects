from pathlib import Path
import sys
p=Path("crates/bae-aex/src/effect.rs")
s=p.read_text()
a="            let mut ok=true;"
s=s.replace(a,'''            if name=="CopyRace" && std::env::var_os("BENCH_RACE").is_some() {
                for _ in 0..3 {
                    let before=Instant::now();
                    for i in 0..30 {
                        let expect=if i%2==0{red}else{green};
                        assert_eq!(make(RenderPurpose::Preview,expect).0,expect);
                    }
                    eprintln!("stamp_us={}",before.elapsed().as_micros()/30);
                }
                return true
            }
'''+a)
s=s.replace('let cancelled=draw("CancelRace");','let cancelled=std::env::var_os("BENCH_RACE").is_some() || draw("CancelRace");')
s=s.replace('let mut comp=RenderComp::new(PrimPath::new("/comps/main").unwrap(),64,64);','let mut comp=RenderComp::new(PrimPath::new("/comps/main").unwrap(),320,180);')
s=s.replace('color,width:64,height:64','color,width:320,height:180')
p.write_text(s)
