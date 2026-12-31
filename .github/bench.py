from pathlib import Path
import struct
import wave
import sys
import os

R = Path("crates/bae-aex-runner")
suites = R/"tests/suites.rs"
s = suites.read_text()
where = s.index("fn draw_list(")
draw = s[where:s.index("\n}",where)+2].replace("fn draw_list(", "fn cost_draw(width:u32,height:u32,").replace("let (width, height) = (16, 4);", "")
normal = """
#[test]
fn ordinary_layers_cost() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    std::fs::write(dir.join("examiner-folder.txt"), dir.to_str().unwrap()).unwrap();
    std::fs::write(dir.join("focused"), []).unwrap();
    let plugin = install(dir, "examiner", false);
    let mut runner = Runner::start_for(Path::new(RUNNER), &plugin).unwrap();
    SETUP
    runner.load(&plugin, 0).unwrap();
    let values = [ParamValue::Int(0), ParamValue::Int(0), ParamValue::None, ParamValue::None];
    let layers = CompList::new(vec![],0.);
    for (w,h) in [(1920,1080),(3840,2160)] {
        let input = vec![44;w*h*4];
        let mut times = Vec::new();
        for _ in 0..31 {
            let at = std::time::Instant::now();
            let out = cost_draw(w as _,h as _,&mut runner,&input,&values,&layers,&FrameContext::default()).unwrap();
            std::hint::black_box(out);
            times.push(at.elapsed().as_secs_f64()*1000.);
        }
        let mut ms = times[1..].to_vec();
        ms.sort_by(f64::total_cmp);
        eprintln!("{}x{} ordinary layer: mean {:.3}ms median {:.3}ms",w,h,ms.iter().sum::<f64>()/30.,ms[15]);
    }
}
"""
suites.write_text(s+"\n"+draw+"\n"+normal.replace("SETUP","bae_aex::effect::enable_channels(&mut runner);" if sys.argv[1]=="after" else ""))
if sys.argv[1]=="before":
    sys.exit(0)

sys.path.insert(0,"tools/aex-examiner")
from auxiliary import exr
Path("bench.exr").write_bytes(exr(3840,2160))
with wave.open('bench.wav','wb') as w:
    w.setparams((2,2,48000,0,"NONE",""))
    w.writeframes(struct.pack("<hh",8192,-4096)*48000*30)
p=Path("crates/bae-aex/src/effect/channels.rs")
init=s[s.index("let mut layer = CompLayer {",s.index("fn examiner_reads_exr_channels")):s.index("let values =",s.index("fn examiner_reads_exr_channels"))]
p.write_text(p.read_text()+"""
#[test]
fn still_plane_cost() {
    use bae_aex_host::ipc::{Footage, LayerFacts, SourceItem, LayerKind};
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    """+init.replace("channels.exr","bench.exr")+"""
    for reset in [true,false] {
        let mut reader=read();
        let now=std::time::Instant::now();
        for _ in 0..30 {
            if reset { reader=read(); }
            let (all,_) = reader(&layer,true,1.,None).unwrap();
            for kind in [*b"DPTH",*b"NRML"] {
                let i=all.iter().position(|ch| ch.1 == i32::from_be_bytes(kind)).unwrap();
                let (_,shm) = reader(&layer,true,1.,Some((i,FLOAT))).unwrap();
                std::hint::black_box(shm.unwrap());
            }
        }
        eprintln!("4K EXR depth and normal, reset={reset}, 30 frames: {:.3}ms/frame, retained {} bytes",now.elapsed().as_secs_f64()*1000./30.,RETAINED.0.load(std::sync::atomic::Ordering::Relaxed));
    }
}
""")
p=Path("crates/bae-render/src/assets.rs")
s=p.read_text()
i=s.index("fn comp_sound_cost")
j=s.index("\n    }",i)
b=s[i:j]
for needle in ['(layers, PrimType::LAYER),','(layers, "source", Value::PrimRef(path("/assets/tone"))),','(layers, "out_point", long.clone()),']:
    assert needle in b
    b=b.replace(needle,needle+needle.replace('layers,','"/comp/layers/b",')+needle.replace('layers,','"/comp/layers/c",'))
b=b.replace("180.0","30.0").replace("0..101","0..31").replace("90.0 +","10.0 +").replace("8820, 44_100","48000, 48_000").replace("read 0.2 s","read 1s, 3 tracks at 48k, 30s comp").replace('let shows = path("/outer/layers/comp");','let shows = path("/comp");')
p.write_text(s[:i]+b+s[j:])
