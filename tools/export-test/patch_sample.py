from pathlib import Path
def edit(path,old,new):
    p=Path("crates")/path
    s=p.read_text()
    assert s.count(old)==1,(p,old)
    p.write_text(s.replace(old,new))
path='bae-aex-runner/examples/takes_memory.rs'
edit(path,'const TAKES: i32 = 1000;', 'const TAKES: i32 = 1;')
edit(path,r'format!("{}\n", std::process::id())',r'format!("{} {} {:?}\n",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis(),unsafe {std::slice::from_raw_parts(from.data.cast::<u8>(),4)})')
