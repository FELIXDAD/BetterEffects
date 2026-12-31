import os,sys,subprocess,struct,plistlib,json
from pathlib import Path
import imageio_ffmpeg
MAC=sys.platform=="darwin"
def make(root):
    clip=root/'moving.mp4'
    subprocess.run([imageio_ffmpeg.get_ffmpeg_exe(),'-nostdin','-loglevel','error','-f','lavfi','-i','color=black:s=3840x2160:r=30:d=12','-f','lavfi','-i','color=red:s=348x690:r=30:d=12','-filter_complex','overlay=x=126+270*t:y=735:shortest=1','-an','-c:v','libx264','-preset','ultrafast','-pix_fmt','yuv420p',str(clip)],check=True)
    return clip

def plugin(root):
    folder=root/'plugins'
    folder.mkdir()
    target=folder/'Delay.aex'
    if MAC:
        c=folder/'Delay.plugin/Contents'
        target=c/'MacOS/Delay'
        target.parent.mkdir(parents=True)
        (c/'Resources').mkdir()
        (c/'Info.plist').write_bytes(plistlib.dumps(dict(CFBundleExecutable='Delay',CFBundlePackageType='BNDL',CFBundleIdentifier='test.bae.delay')))
        u=lambda n:struct.pack('>I',n)
        pas=lambda b:bytes([len(b)])+b
        props={b'kind':b'eFKT',b'name':pas(b'ScrubProbe'),b'catg':pas(b'Test'),b'ma64':pas(b'Main'),b'mi64':pas(b'Main'),b'eVER':u(1<<19),b'eMNA':pas(b'ScrubProbe')}
        p=u(0)+u(len(props))+b''.join(b'8BIM'+k+u(0)+u(len(v))+v+bytes(-len(v)%4) for k,v in props.items())
        data=u(len(p))+p
        table=bytes(24)+struct.pack('>HHH4sHHHHII',28,50,0,b'PiPL',0,10,16000,65535,0,0)
        (c/'Resources/Delay.rsrc').write_bytes(struct.pack('>4I',256,256+len(data),len(data),len(table))+bytes(240)+data+table)
    src=root/'delay.rs'
    code=Path(__file__).with_name('test_plug_in.rs').read_text()
    src.write_text(code.replace('let mut pixel', '''std::thread::sleep(std::time::Duration::from_millis(300));
            use std::io::Write;
            let _ = std::fs::OpenOptions::new().append(true).create(true).open(env!("COUNT_LOG")).unwrap().write_all(b"1");
            let mut pixel'''))
    subprocess.run(['rustc','--edition','2024','--crate-type','cdylib','-C','panic=abort','-O','-o',target,src],cwd=root,check=True,env={**os.environ,'PLUG_IN_NAME':'ScrubProbe','PLUG_IN_COLOR':'255,0,0','COUNT_LOG':str(root/'count')})
    os.environ.update(BAE_AEX_PLUGIN_PATH=str(folder),BAE_AEX_ONLY_PLUGIN_PATH='1')

def scene(kind,clip):
    if kind=='video':
        return 'var c=app.project.items.addComp("Scrub",640,360,1,12,30);var l=c.layers.add(app.project.importFile(new ImportOptions(new File('+json.dumps(clip.as_posix())+'))));l.transform.scale.setValue([100/6,100/6]);l.selected=false;c.openInViewer();l.source.width;'
    w=6 if kind=='fx' else 1
    s=f'var k={w};var c=app.project.items.addComp("Scrub",640*k,360*k,1,12,30);var l=c.layers.addSolid([1,0,0],"Block",58*k,115*k,1,12);l.transform.position.setValueAtTime(0,[50*k,180*k]);l.transform.position.setValueAtTime(12,[590*k,180*k]);l.selected=false;'
    if kind=='fx':
        s+='var a=c.layers.addSolid([1,1,1],"Adjustment",640*k,360*k,1,12);a.adjustmentLayer=true;for(var i=0;i<10;i++){a.property("Effects").addProperty("ADBE Gaussian Blur 2").property(1).setValue(24);}a.selected=false;'
    if kind=='plugin':
        s+='l.property("Effects").addProperty("ScrubProbe");'
    return s+'c.openInViewer();"ok";'
