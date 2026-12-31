from pathlib import Path
p=Path('crates/bae-render/tests/collapse.rs')
s=p.read_text()
a=s.index('fn advanced_collapsed_cards_sort_across_precomps()')
s=s[:a]+s[a:].replace('        s.draw(&mut r)', '''        let img = s.draw(&mut r);
        let mode = if cross {"cross"} else if collapse {"on"} else {"off"};
        let top = if red_top {"red"} else {"blue"};
        let prefix = std::env::var("OUT").unwrap();
        std::fs::write(format!("{prefix}-{mode}-{top}.rgba"), &img.data).unwrap();
        eprintln!("{mode} {top} x320={:?}, x385={:?}",img.px(320,180),img.px(385,180));
        img''')
p.write_text(s)
