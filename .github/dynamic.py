from pathlib import Path
p=Path("crates/bae-gpu/src/wgsl_pack.rs")
s=p.read_text().replace('Kind::Packed(pack, from, file) => pack.text(&name(from, file)),','''Kind::Packed(pack, from, file) => {
                if let Ok(dir) = std::env::var("MEASURE_SHADER_DIR") {
                    let path = std::path::Path::new(&dir).join(std::path::Path::new(file).file_name().unwrap());
                    if path.is_file() {
                        return String::leak(std::fs::read_to_string(path).unwrap());
                    }
                }
                pack.text(&name(from,file))
            },''')
assert 'MEASURE_SHADER_DIR' in s
p.write_text(s)
p=Path("crates/bae-effects/src/categories/simulation/particles/engine.rs")
s=p.read_text().replace("pass.draw(0..4, first..end);","""let vertices = if kind == Kind::Classic && p.f(9) == 13. {
                std::env::var("MEASURE_CROSS_VERTICES").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(4)
            } else { 4 };
            pass.draw(0..vertices, first..end);""",1)
assert "MEASURE_CROSS_VERTICES" in s
s=s.replace('entry_point: Some("vertex"),','entry_point: Some(if entry=="classic_star" && std::env::var_os("MEASURE_CROSS_VERTICES").is_some() {"star_vertex"} else {"vertex"}),',1)
p.write_text(s)
p=Path('crates/bae-effects/src/packed.rs')
s=p.read_text()
a=s.index('    PACKAGES.file(name)')
s=s[:a]+'''    if let Ok(dir) = std::env::var("MEASURE_PACKAGE_DIR") {
        let path = std::path::Path::new(&dir).join(name);
        if path.is_file() { return Vec::leak(std::fs::read(path).unwrap()); }
    }
'''+s[a:]
s=s.replace('    PACKAGES.text(name)','    std::str::from_utf8(file(name)).unwrap()')
p.write_text(s)
