"""Reproduce the tiny uncompressed sequence, using no uploaded media files."""
import hashlib, struct, os, sys
from pathlib import Path
p=lambda fmt,*args:struct.pack('<'+fmt,*args)
def field(name,kind,data):
    return name.encode()+b'\0'+kind.encode()+b'\0'+p('I',len(data))+data
def frame(index):
    names='A B G Motion.X Motion.Y Normal.X Normal.Y Normal.Z ObjectID R Z'.split()
    channels=b''.join(name.encode()+b'\0'+p('IIII',0 if name=='ObjectID' else 2,0,1,1) for name in names)+b'\0'
    head=p('II',20000630,2)+field('channels','chlist',channels)+field('compression','compression',b'\0')
    head+=b''.join(field(name,'box2i',p('4I',0,0,16,4)) for name in ('dataWindow','displayWindow'))
    head+=field('lineOrder','lineOrder',b'\0')+field('pixelAspectRatio','float',p('f',1))
    head+=field('screenWindowCenter','v2f',p('ff',0,0))+field('screenWindowWidth','float',p('f',1))+b'\0'
    assert len(head)==499
    offsets,rows=b'',b''
    for y in range(5):
        row=b''
        for k,value in enumerate([1.,0.,.5,2.,-1.,.5,-.5,0.,16777217,.25,42.5]):
            for x in range(17):
                n=value
                if index==1 and k in (8,10):n=(3200 if k==8 else 55)+17*y+x
                row+=p('I' if k==8 else 'f',n)
        offsets+=p('Q',len(head)+40+len(rows))
        rows+=p('II',y,len(row))+row
    return head+offsets+rows
def files(folder,verify=False):
    for i in range(3):
        data=frame(i)
        path=folder/f'Depth{i:04}.exr'
        if verify: assert data==path.read_bytes(),path
        else:path.write_bytes(data)
        print(path.name,hashlib.sha256(data).hexdigest())
if sys.argv[1]=='verify':
    files(Path(sys.argv[2]),True)
    sys.exit(0)
folder=Path('crates/bae-aex-runner')
if sys.argv[1]=='prepare':
    out=Path(os.environ['RUNNER_TEMP'])/'sequence020'
    out.mkdir(exist_ok=True)
    files(out)
    src=(folder/'examples/reads_depth.rs').read_text()
    src=src[:src.index('            let depth =')]+Path(__file__).with_name('sequence_body.rs').read_text()
    (folder/'examples/reads_sequence.rs').write_text(src)
    test=(folder/'tests/depth.rs').read_text()
    test=test[:test.index('use exr::')] + 'use bae_aex_host::ipc::Moment;\n' + test[test.index('use std::path::Path;'):]
    test=test[:test.index('#[test]')]+'''#[test]
fn registered_channels_from_reverse_mapped_moments() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::path::PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap()).join("sequence020").join("Depth0000.exr");
'''+test[test.index('    let plugin ='):]
    test=test.replace('"reads_depth"', '"reads_sequence"').replace('frame: None,','frame: Some(1),')
    test=test[:test.index('    let layers =')] + '''    let mut context=FrameContext::default();
    for (time,index) in [(0.0,2),(0.08,0)] {
        let mut at=layer.clone();
        let exr=at.facts.as_mut().unwrap().source.as_mut().unwrap().footage.as_mut().unwrap().exr.as_mut().unwrap();
        exr.frame=Some(index);
        context.moments.push(Moment{time,layers:vec![at],masks:Vec::new()});
    }
    let layers=CompList::new(vec![layer],0.04);
    let at=FrameTime{time:1024,step:1024,scale:25600};
    let input=vec![0;Depth::Eight.world_bytes(width,height)];
    let pixels=runner.render(1,at,&[],frame,&input,&[],&layers,&context).expect("13 channels, forward and reverse time, vector sizes and 32-bit IDs");
    assert_eq!(&pixels[..4], &[255,13,6,0]);
}
'''
    (folder/'tests/remap020.rs').write_text(test)
    with (folder/'Cargo.toml').open('a') as f:f.write('\n[[example]]\nname="reads_sequence"\ncrate-type=["cdylib"]\n')
