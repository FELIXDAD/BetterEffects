from pathlib import Path
import hashlib,os,re,subprocess as sp,sys,zipfile,json
from PIL import Image,ImageChops
out=Path('ui-result').resolve()
out.mkdir(exist_ok=True)
def run(exe,name):
    home=Path('home-'+name).resolve()
    home.mkdir()
    shot=out/(name+'.bmp')
    env=dict(os.environ,BAE_HOME=str(home),BAE_SMOKE_SCREENSHOT=str(shot),WGPU_DEBUG="0")
    log=out/(name+'.log')
    with log.open('wb') as f:
        sp.run([str(exe.resolve()),'--headless','--smoke-test','30'],env=env,stdout=f,stderr=sp.STDOUT,check=True)
    stats=re.findall(r'UI_STATS (\d+) (\d+) (\d+) (\d+) (\d+)',log.read_text('utf8',errors='replace'))
    if name.startswith('probe'):
        assert len(stats)==30,len(stats)
        (out/(name+'.json')).write_text(json.dumps([[int(i) for i in row] for row in stats]))
        print(name,stats[-1])
    assert shot.stat().st_size>10000
def compare(name):
    with Image.open(out/(name+'15.bmp')) as a, Image.open(out/(name+'16.bmp')) as b:
        assert a.size==b.size==(1280,720)
        d=ImageChops.difference(a.convert('RGB'),b.convert('RGB'))
        pts=[(i%1280,i//1280) for i,v in enumerate(d.getdata()) if any(v)]
        rows=sorted(set(y for x,y in pts))
        spans=[]
        for y in rows:
            if not spans or spans[-1][-1]+1<y:spans.append([])
            spans[-1].append(y)
        boxes=[]
        for group in spans:
            xs=[x for x,y in pts if group[0]<=y<=group[-1]]
            boxes.append([min(xs),group[0],max(xs),group[-1],len(xs)])
        data=dict(pixels=len(pts),bbox=d.getbbox(),peaks=d.getextrema(),regions=boxes)
        print(name,data)
        (out/(name+'.json')).write_text(json.dumps(data))
if sys.argv[1]=='archives':
    for n,z,sha in [('15',Path('old.zip'),'aa0fb05327463a9da999d5c0ff12b813dabbc70ccab96f4fde5c4425c0bf656e'),('16',next(Path('candidate').rglob('BAE-0.2.16-x86_64-windows.zip')),'5b36227ab90ec95b2762e84d20d1428a57d862acd74e4130591bbefec3da0847')]:
        assert hashlib.sha256(z.read_bytes()).hexdigest()==sha
        d=Path('bin'+n)
        with zipfile.ZipFile(z) as f:f.extractall(d)
        exe,=d.rglob('bae.exe')
        run(exe,'archive'+n)
    compare('archive')
else:
    src=Path('apps/bae/src/ui/renderer.rs')
    raw=src.read_bytes()
    text=raw.decode()
    target='let mut paint_jobs = egui_ctx.tessellate('
    start='self.renderer.render(&mut pass, &paint_jobs, &screen);'
    assert text.count(target)==text.count(start)==1
    text=text.replace(target,'let ui_shapes = output.shapes.len();\n        '+target)
    text=text.replace(start,r"""
            // Count the exact indexed draws accepted by egui-wgpu 0.36.2 in the SDR pass.
            let (mut vertices, mut draws, mut skipped, mut indices) = (0usize, 0usize, 0usize, 0usize);
            assert!(!extended && hdr_meshes.is_empty());
            for job in &paint_jobs {
                let egui::epaint::Primitive::Mesh(mesh) = &job.primitive else {
                    panic!("unexpected callback");
                };
                let edge = |x: f32, axis: usize| ((x * screen.pixels_per_point).round() as u32).min(screen.size_in_pixels[axis]);
                let rect = job.clip_rect;
                if edge(rect.max.x, 0) <= edge(rect.min.x, 0) || edge(rect.max.y, 1) <= edge(rect.min.y, 1)
                   || self.renderer.texture(&mesh.texture_id).is_none() {
                    skipped += 1;
                    continue;
                }
                vertices += mesh.vertices.len();
                indices += mesh.indices.len();
                draws += 1;
            }
            eprintln!("UI_STATS {ui_shapes} {vertices} {draws} {indices} {skipped}");
            """+start)
    for n,sha in [('15','476c34c25f81a618b5366fd034d227c3fc5a1646'),('16','0d83a00f1627b48c0e890ac63b99639204f78b2b')]:
        sp.run(['git','switch','--detach',sha],check=True)
        assert src.read_bytes()==raw
        try:
            src.write_bytes(text.encode())
            sp.run(['cargo','build','--locked','-p','bae'],env=dict(os.environ,BAE_BUILD_SHA=sha),check=True)
            run(Path('target/debug/bae.exe'),'probe'+n)
        finally:src.write_bytes(raw)
    compare('probe')
