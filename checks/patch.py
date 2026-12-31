from pathlib import Path
p=Path('crates/bae-aex/src/effect.rs')
s=p.read_text()
i=s.rindex('timing!(',0,s.index('"{}: frame at {} s rendered ahead:'))
s=s[:i]+'eprintln!("AHEAD {} {}",params.effect.path.as_str(),params.comp_time.as_seconds());\n            '+s[i:]
a=s.index('    let Some(total) =',s.index('fn card_has_room()'))
b=s.index('    // (A larger card',a)
s=s[:a]+'''    let (total, used) = match std::env::var("PROFILE_3207").unwrap().as_str() {
        "big" => (16_u64<<30,6_u64<<30),
        "integrated" => (512_u64<<20,128_u64<<20),
        _ => (8_u64<<30,3_u64<<30),
    };
    let fits = room_on_card(total,Some(used));
    eprintln!("ROOM {total} {used} {fits}");
'''+s[b:]
s=s.replace('let off = is_off_the_card(&users, self.pid.load(Relaxed));','let off = is_off_the_card(&users, self.pid.load(Relaxed)) && std::env::var_os("PROFILE_3207").is_none();')
p.write_text(s)
