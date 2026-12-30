from pathlib import Path
import json
t = Path("crates/bae-effects/tests")
p=t/"ae/golden.rs"
s=p.read_text()
a=s.index("    let golden =")
b=s.index("    let Some(gpu)",a)
s=s[:a]+'''    let golden = std::env::var("GOLDEN")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ae/golden"));
    let cases = harness::parse_cases(include_str!("wave.json"));
    assert_eq!(cases.len(),2);
    let output=std::path::PathBuf::from(std::env::var("WAVE_OUTPUT").unwrap());
'''+s[b:]
s=s.replace("        let (max, mean, o1, o3)",'''        harness::write_png(&output.join(format!("{}.png",case.name)),&bae);
        let (max, mean, o1, o3)''')
s=s.replace("    let mut failures",'''    println!("Backend {:?}, device type {:?}",gpu.adapter_info().backend,gpu.adapter_info().device_type);
    let mut failures''')
p.write_text(s)
cases=json.loads((t/"ae/cases-distort.json").read_text())["cases"]
(t/"ae/wave.json").write_text(json.dumps(dict(cases=[r for r in cases if r['name'] in ['distort_wave_time','distort_wave_time_fine']])))
