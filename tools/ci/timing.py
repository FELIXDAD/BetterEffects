from pathlib import Path
import hashlib, json, os, statistics, subprocess as sp, sys, tempfile
assert os.environ.get("GITHUB_ACTIONS")=="true" and sys.platform=="win32"
temp=Path(os.environ["RUNNER_TEMP"])
dest=temp/'pairs'
if sys.argv[1]=='prepare':
    test=Path('crates/bae-aex-runner/tests/hot_copy.rs')
    src=Path('crates/bae-aex-runner/examples/looks.rs')
    data=src.read_bytes()
    text=data.decode().replace("\r\n","\n")
    marker='(*i.utils).copy.expect("there")(i.effect_ref, input, output, none, none);'
    assert text.count(marker)==1 and not test.exists()
    step=r'''
                use std::time::Instant;
                static TICKS: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
                let mut times = TICKS.lock().unwrap();
                times.push(Instant::now());
                if times.len() <= 3 {
                    let o=&*output;
                    let root=std::path::PathBuf::from(std::env::var_os("BAE_PAIR_DATA").unwrap());
                    let mut raw = Vec::new();
                    for y in 0..o.height as isize {
                        let row=o.data.cast::<u8>().byte_offset(y*o.rowbytes as isize);
                        let pixels=std::slice::from_raw_parts_mut(row,o.width as usize*4);
                        pixels[1]=i.current_time as u8;
                        raw.extend_from_slice(pixels);
                    }
                    std::fs::write(root.join(format!("{}.argb",times.len())),raw).unwrap();
                }
                if times.len()==103 {
                    let root=std::path::PathBuf::from(std::env::var_os("BAE_PAIR_DATA").unwrap());
                    let t=times[3..].windows(2).map(|p|p[1].duration_since(p[0]).as_nanos().to_string()).collect::<Vec<_>>();
                    std::fs::write(root.join("ns.txt"),t.join("\n")).unwrap();
                }'''
    try:
        dest.mkdir()
        src.write_bytes(text.replace(marker,marker+step).encode())
        test.write_text('mod install;\n#[test]\nfn fixture(){let p=std::env::var_os("BAE_PAIR_PATH").unwrap(); install::install_as(std::path::Path::new(&p),"looks","Looks","BAE Looks");}\n')
        sp.run(['cargo','build','--locked','-p','bae-aex-runner','--example','looks'],check=True)
        sp.run(['cargo','test','--locked','-p','bae-aex-runner','--test','hot_copy'],check=True,env={**os.environ,'BAE_PAIR_PATH':str(dest)})
    finally:
        src.write_bytes(data)
        test.unlink(missing_ok=True)
    assert (dest/"Looks.aex").is_file()
    sys.exit(0)
runs={}
for key,root,expected in [('before',temp/'previous'/'base','329a08593b17a80772a053f87ad8b4e58d1880a3'),('after',temp/'candidate'/'fixed','afffdb0d155b2c7f07535334d9bc9eaec7049a7f')]:
    meta=json.loads((root/'source.json').read_text())
    path=root/'bae-aex-runner.exe'
    dig=hashlib.sha256(path.read_bytes()).hexdigest()
    assert meta['commit']==expected and meta[path.name][1]==dig
    if key=='before':assert dig=='062cf522a03beb4337ccd9725e8ec69654f6bc4671f1688bfe70c7df078560ee'
    if key=='after':assert dig=='86d5feda3daad2a99ce37f2394e8bf953246d82cbb338a61d2bc36d3f7f3dc59'
    runs[key]=path.resolve()
samples={'before':[],'after':[]}
reference=None
for pair in range(3):
    for name in (['after','before'] if pair==1 else ['before','after']):
        with tempfile.TemporaryDirectory(dir=temp) as td:
            out=Path(td)
            p=sp.run([runs[name],"try","--frames","1920x1080x103",dest/"Looks.aex"],env={**os.environ,'BAE_PAIR_DATA':td,'BAE_AEX_ONLY_PLUGIN_PATH':'1','BAE_AEX_PLUGIN_PATH':str(dest),'BAE_HOME':td},capture_output=True,timeout=140)
            print(name,p.returncode,p.stdout[-300:],p.stderr[-300:],flush=True)
            p.check_returncode()
            frames=[(out/f'{i}.argb').read_bytes() for i in [1,2,3]]
            assert all(len(f)==1920*1080*4 for f in frames) and [f[1] for f in frames]==[0,1,2]
            if reference is None:reference=frames
            assert reference==frames
            t=[int(n) for n in (out/'ns.txt').read_text().splitlines()]
            assert len(t)==99
            samples[name].append(t)
medians={name:[statistics.median(t) for t in a] for name,a in samples.items()}
print('identical 3-frame ARGB, medians (ns)',medians,flush=True)
data={'ns':samples,'medians':medians,'difference_pct':100*(statistics.median(medians['after'])/statistics.median(medians['before'])-1)}
Path("results/draw-pairs.json").write_text(json.dumps(data))
print('delta (%)',data['difference_pct'],flush=True)