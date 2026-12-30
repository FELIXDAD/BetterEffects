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
    let cases = harness::parse_cases(include_str!("sel.json"));
    assert!(!cases.is_empty());
    let output=std::path::PathBuf::from(std::env::var("FX_OUTPUT").unwrap());
'''+s[b:]
s=s.replace("        let (max, mean, o1, o3)",'''        harness::write_png(&output.join(format!("{}.png",case.name)),&bae);
        let (max, mean, o1, o3)''')
s=s.replace("    let mut failures",'''    println!("Backend {:?}, device type {:?}",gpu.adapter_info().backend,gpu.adapter_info().device_type);
    let mut failures''')
p.write_text(s)

names=set(json.loads(Path('.github/names.json').read_text()))
cases=[]
for f in sorted((t/'ae').glob('cases*.json')):
    doc=json.loads(f.read_text())
    if not isinstance(doc,dict):continue
    for case in doc.get('cases',[]):
        if not case['name'].startswith(('vegas_mask','vegas_open','vegas_bunched')) and case.get('effect') in names and (t/'ae/golden'/(case['name']+'.png')).is_file():
            cases.append(case)
print("Selected",len(cases),[c["name"] for c in cases])
(t/'ae/sel.json').write_text(json.dumps(dict(cases=cases)))
