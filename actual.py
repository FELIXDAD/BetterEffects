from pathlib import Path
import sys
src=Path(__file__).parent
if sys.argv[1]=='runner':
    code=(src/'instrument.py').read_text()
    exec(code[:code.index("edit('bae-aex-host")]+code[code.index('# Neither'):code.index('# The Linux build')])
    p=Path('crates/bae-aex-runner/examples/takes_memory.rs')
    s=p.read_text().replace('const TAKES: i32 = 1000;', 'const TAKES: i32 = 1;')
    s=s.replace('take(megabytes.max(0) as usize * (1 << 20));','if from.width>100 { take(1<<20); }')
    p.write_text(s)
    p=Path('crates/bae-aex-runner/src/main.rs')
    s=p.read_text().replace('Ok(m) => self.shm = Some(m),','Ok(m) => {eprintln!("ACTUAL MAP {}",std::process::id());self.shm = Some(m)},')
    p.write_text(s)
    sys.exit(0)
p=Path("crates/bae-aex/src/effect.rs")
s=p.read_text()
a="            let kept = held.is_some();"
code=(src/'bench.py').read_text()
start=code.index('            if self.def.match_name')
end=code.index('                if w<1000')
s=s.replace(a,a+'\n'+code[start:end].replace('TEST CopyRace','BAE Takes Memory')+'            }',1)
a="self.note_own(ctx.gpu, params, (steps[1], steps[2]));"
s=s.replace(a,'''if self.def.match_name=="BAE Takes Memory" && std::thread::current().name()==Some("red") {
        RED_DONE.store(true, std::sync::atomic::Ordering::Release);
        std::thread::sleep(Duration::from_millis(20));
    }
    '''+a,1)
a='#[cfg(test)]\nmod tests {'
helper="""
    fn actual_copy()->Arc<AexEffect>{
        let name="BAE Takes Memory";
        let path=std::path::PathBuf::from(std::env::var_os("COPY_PLUGIN").unwrap());
        let exe=std::path::PathBuf::from(std::env::var_os("COPY_EXE").unwrap());
        let mut runner=Runner::start(&exe).unwrap();
        let info=runner.load(&path,0).unwrap();
        assert_eq!(info.match_name,name);
        eprintln!("LOADED {name} via {} params={}",runner.pid(),info.params.len());
        let plugin=Arc::new(Plugin::new(path,0,name.to_owned(),exe,Notices::default(),name.to_owned(),
            Arc::new(crate::learned::Learned::load(std::env::temp_dir().join("no-settings.json")))));
        plugin.state.lock().runner=Some(runner);
        Arc::new(AexEffect::new(
            EffectDef{match_name:name.to_owned(),name:name.into(),category:String::new(),plugin:None,params:Vec::new(),thread_safe:false,gpu:false},
            plugin,info.params,info.caps))
    }
"""
bench=(src/'bench.rs').read_text()
bench=bench[:bench.index('            let plugin=')]+'''            let effect=actual_copy();
'''+bench[bench.index('            let make='):]
bench=bench.replace('TEST CopyRace','BAE Takes Memory').replace('Value::Vec2([i as f64,1.0])','Value::Int((i+2) as _)').replace('320u32,180u32,50','320u32,180u32,12').replace('320,180,50','320,180,12').replace('320,180,30','320,180,12')
race=(src/'race.rs').read_text()
race=race[:race.index('            let plugin=')]+'''            let effect=actual_copy();
'''+race[race.index('            let make='):]
race=race.replace('format!("TEST {name}")','"BAE Takes Memory".to_owned()')
race=race[:race.index('        let cancelled=')]+'''        println!("correct_pixels={copied}");
        assert!(copied);
    }
'''
counters=''.join('static '+x+':std::sync::atomic::AtomicUsize=std::sync::atomic::AtomicUsize::new(0);\n' for x in ('CALLS','SWAPS','SKIPS','PEAK'))+'static LAST:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);\nstatic RED_DONE:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);\n'
assert a in s
p.write_text(s.replace(a,counters+a+helper+bench+race))
