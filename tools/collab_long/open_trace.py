"""Temporary timing and resident-set probes. Use the same probes on both builds."""
from pathlib import Path
src=Path('crates/bae-model/src')
p=src/'lib.rs'
p.write_text(p.read_text()+'''
pub(crate) fn mark(phase:&str, count:usize, elapsed:std::time::Duration) {
    let status=std::fs::read_to_string("/proc/self/status").unwrap();
    let kv:Vec<_>=status.lines().filter(|l| l.starts_with("VmRSS:") || l.starts_with("VmHWM:")).collect();
    eprintln!("PROFILE {phase} bytes={count} us={} {}",elapsed.as_micros(),kv.join(" "));
}
''')
p=src/'project/container.rs'
s=p.read_text()
needle='            f.read_to_end(&mut buf).map_err(zip::result::ZipError::Io)?;'
assert needle in s
s=s.replace(needle,'            let tic=std::time::Instant::now();\n'+needle+'''
            if name.ends_with(".loro"){crate::mark("decoded",buf.len(),tic.elapsed());}''')
p.write_text(s)
p=src/'sublayer.rs'
s=p.read_text()
if 'fn from_owned_snapshot(' in s:
    start=s.index('fn from_owned_snapshot(')
    needle='let bytes = loro::bytes::Bytes::from(bytes);'
    pos=s.index(needle,start)
    s=s[:pos]+'let tic=std::time::Instant::now(); let size=bytes.len();\n        '+s[pos:]
    needle='Ok(Self::from_baseline(id, doc))'
    assert needle in s
    s=s.replace(needle,"""crate::mark("import",size,tic.elapsed());
        let tic=std::time::Instant::now();
        let layer=Self::from_baseline(id,doc);
        crate::mark("mirror",size,tic.elapsed());
        Ok(layer)""",1)
else:
    needle='layer.doc.import(bytes)?;\n        layer.rebuild();'
    assert needle in s
    s=s.replace(needle,'''let tic=std::time::Instant::now();
        layer.doc.import(bytes)?;
        crate::mark("import", bytes.len(),tic.elapsed());
        let tic=std::time::Instant::now();
        layer.rebuild();
        crate::mark("mirror", bytes.len(),tic.elapsed());''',1)
p.write_text(s)
