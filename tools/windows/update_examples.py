from pathlib import Path
examples = Path("crates/bae-aex-runner/examples")
p = examples / "stays.rs"
s = p.read_text()
needle = '    static DOWN: AtomicBool = AtomicBool::new(false);'
assert s.count(needle) == 1
p.write_text(s.replace(needle, '''    if file().with_extension("hold").exists() {
        say(&format!("hung {}", std::process::id()));
        std::thread::sleep(std::time::Duration::from_secs(120));
        return 0;
    }
''' + needle))
p = examples / "opens_windows.rs"
s = p.read_text()
needle = 'windows::open("BAE starts", 700);'
assert s.count(needle) == 1
p.write_text(s.replace(needle, 'std::thread::sleep(std::time::Duration::from_secs(3));'))
