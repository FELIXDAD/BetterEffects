"""Generate a temporary release benchmark from the exact integration fixture."""
import json, os, re, statistics, subprocess, sys
from pathlib import Path
out=Path(os.environ['RUNNER_TEMP'])/'results'
dist=Path(os.environ['RUNNER_TEMP'])/'bins'
if sys.argv[1] == 'measure':
    times={k:[] for k in ('before','after')}
    for i in range(3):
        for label in ('before','after') if i!=1 else ('after','before'):
            exe=dist/label/'exr_frame.exe'
            run=subprocess.run([exe],stdout=subprocess.PIPE,text=True,timeout=240,check=True)
            print(label, i, run.stdout,flush=True)
            times[label].append(int(re.search(r'ns=(\d+)',run.stdout)[1])/1e6/180)
    medians={k:statistics.median(v) for k,v in times.items()}
    result={'rounds_ms_per_frame':times,'medians':medians,'delta_pct':100*(medians['after']/medians['before']-1.)}
    print(json.dumps(result,indent=2))
    (out/'paired.json').write_text(json.dumps(result,indent=2))
    sys.exit(0)
folder=Path('crates/bae-aex-runner')
test=(folder/'tests/depth.rs').read_text()
test=test.replace('mod install;', '').replace('use std::path::Path;', '')
test=test[:test.index('#[test]')]+'fn main() {\n'+test[test.index('    let dir ='):]
test=test.replace('pos.1 * 17 + pos.0','(pos.1 * 1920 + pos.0) % 253').replace('(17, 5)','(1920, 1080)')
test=test[:test.index('    let plugin =')] + '''
    let exe = std::env::current_exe().unwrap();
    let plugin = exe.with_file_name("reads_depth.aex");
    let mut runner = Runner::start_for(&exe.with_file_name("bae-aex-runner.exe"),&plugin).unwrap();
''' + test[test.index('    runner.load'):]
test=test.replace('    for time in 0..3 {','''    let run = |runner:&mut Runner,time:i32,check:bool|{
''').replace('        for (y, row)', '        if !check {std::hint::black_box(pixels); return;}\n        for (y, row)').replace('.take(17)', '.take(1920)').replace('(y * 17 + x) as u8','((y * 1920 + x) % 253) as u8')
test=test[:test.rindex('    }')] + '''    };
    for frame in 0..3 {run(&mut runner,frame,true);}
    for frame in 0..10 {run(&mut runner,frame,false);}
    let start=std::time::Instant::now();
    for frame in 0..180 {run(&mut runner,frame,false);}
    println!("compared 3 full frames; 180 frames ns={}",start.elapsed().as_nanos());
}
'''
assert '1080' in test and 'if !check' in test and 'install::' not in test
(folder/'examples/exr_frame.rs').write_text(test)
with (folder/'Cargo.toml').open('a') as f:f.write('\n[[example]]\nname="exr_frame"\n')
