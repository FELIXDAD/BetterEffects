from pathlib import Path
import os, sys, json, time, subprocess, shutil, threading, traceback

root = Path(__file__).resolve().parents[2]
stamp = "std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros()"

def probe():
    def insert(file, anchor, code, before=False):
        f = root / "apps/bae/src/shell" / file
        s = f.read_text(encoding="utf-8")
        assert s.count(anchor) == 1, (file, anchor)
        c = "\n" + code.replace("STAMP", stamp) + "\n"
        f.write_text(s.replace(anchor, (c+anchor if before else anchor+c)), encoding="utf-8")
    insert("mod.rs","self.run_panel_messages(event_loop, drawn);", """
        static START: std::sync::Once=std::sync::Once::new();
        START.call_once(||{
            let proxy=self.proxy.clone();
            let path=std::env::var_os("BAE_PROBE_COMMAND").unwrap();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if std::path::Path::new(&path).is_file() {
                    let _=proxy.send_event(UserEvent::Repaint{delay:std::time::Duration::ZERO});
                }
            });
        });
        if let Some(path)=std::env::var_os("BAE_PROBE_COMMAND")
            && let Ok(id)=std::fs::read_to_string(&path)
            && std::fs::remove_file(&path).is_ok() {
            eprintln!("TRACE {} toggle {}",STAMP,id);
            if id == "timeline.zoom_in" {
                self.pending.push(Invocation::new("timeline.zoom_in"));
            } else {
            let mut params=serde_json::json!({"id":id,"toggle":true});
            if std::env::var_os("PROBE_DOCKED").is_none() {
                params["float"]=serde_json::json!([420,320]);
            }
            self.pending.push(Invocation::with_params(ids::OPEN_PANEL,params));
            }
            self.request_redraw();
        }
    """)
    tex = """output.textures_delta.set.get(&egui::TextureId::default()).into_iter().flatten()
        .map(|d| (d.pos,d.image.size())).collect::<Vec<_>>()"""
    insert("mod.rs","let (mut float_passes, float_textures) = {", """
        eprintln!("TRACE {} root {} max={} ppp={} os={} font={:?}",STAMP,self.ui_passes,
          view.egui_ctx.input(|i|i.max_texture_side),output.pixels_per_point,view.window.scale_factor(),"""+tex+");",True)
    insert("floating.rs","let output = ctx.run_ui(input, |ui| {", """
        eprintln!("TRACE {} nested max={} ppp={}",STAMP,ui.ctx().input(|i|i.max_texture_side),ui.ctx().pixels_per_point());
    """)
    insert("floating.rs","self.deltas.push(output.textures_delta);",
       'eprintln!("TRACE {} child font={:?}",STAMP,'+tex+');',True)
    insert("../../../../crates/bae-ui-motion/src/timeline/layer_bar.rs","self.bars.push((bar, layer.clone()));", """
        if bar.width() < 12. {
            eprintln!("TRACEBAR {} {} {} {}",bar.left(),bar.right(),bar.center().y,ui.ctx().pixels_per_point());
        }
    """)
    insert("cep_views.rs","if !self.views.contains_key(&placement.panel) {",'eprintln!("TRACE {} web-start",STAMP);')
    insert("cep_views.rs","Ok((webview, loaded)) => {",'eprintln!("TRACE {} webview", STAMP);')

scene = """
var c=app.project.items.addComp("Timeline",640,360,1,10,30);
var p=app.project.items.addComp("Nested",640,360,1,10,30);
p.layers.addSolid([.3,.6,.9],"Inside",640,360,1);
function row(name,t,d,comment,col){
  var l=c.layers.add(p);l.name=name;l.inPoint=t;l.outPoint=t+d;l.label=col;
  if(comment){var m=new MarkerValue(comment);l.marker.setValueAtTime(t,m);}
}
c.layers.addSolid([.3,.6,.9],"Background",640,360,1);
row("Three",2,3/30,"",4); row("Two",1,2/30,"",4);row("One",0,1/30,"",4);
row("Wide",1,6,"Cut",9);row("Comment",1,1.3,"A much longer description for this cut",9);
row("Short",1,.30,"Cut",9);row("Narrow",1,.10,"Cut",9);
c.openInViewer();"ready";
"""

def go():
    import mss
    from PIL import Image, ImageChops
    from bae_window import Bae, until, U
    exe, out = [Path(p).resolve() for p in sys.argv[1:]]
    home = out/"home"
    (home/"config").mkdir(parents=True)
    signal = home/"probe"
    os.environ.update(HOME=str(home),BAE_HOME=str(home),BAE_PROBE_COMMAND=str(signal))
    src=root/"plugins/examples/panel-align"
    def command(*args):
        r=subprocess.run([exe,"plugin",*args,"--json"],capture_output=True,encoding="utf-8",timeout=30)
        print(args[0],r.returncode,r.stdout[-600:],r.stderr[-200:])
        return json.JSONDecoder().raw_decode(r.stdout[r.stdout.index("{"):])[0]
    try:
        info=command("info",src)
        command("install",src,*(["--approve",info["approval"]] if "approval" in info else []))
    except Exception:
        traceback.print_exc()
    shutil.copytree(root/"plugins/examples/stagger",home/"plugins/com.example.stagger")
    script=exe.parent/"Scripts/ScriptUI Panels/Sizes.jsx"
    script.parent.mkdir(parents=True,exist_ok=True)
    script.write_text('(function(host){var w=host instanceof Panel?host:new Window("palette","Sizes");w.add("statictext",undefined,"Sizes");w.layout.layout(true);if(w instanceof Window)w.show();})(this);')
    settings={"appearance.language":"en" if os.environ.get("PROBE_ENGLISH") else "zh-CN","updates.check_automatically":False,
        "updates.install_automatically":False,"startup_repair.enable_home_screen":False,
        "previews.cache_frames_when_idle":False}
    b=Bae(str(exe),str(out),settings,home=str(home))
    def js(source):
        return b.tool("script_run",source=source)
    def now():
        return time.time_ns()//1000
    def toggle(id):
        tmp=signal.with_suffix(".tmp")
        tmp.write_text(id)
        os.replace(tmp,signal)
        for _ in range(300):
            if not signal.exists():break
            assert b.process.poll() is None
            time.sleep(.1)
        assert not signal.exists(),id
    def clip(name,id):
        ready=threading.Event()
        frames=[]
        def record():
            with mss.mss() as d:
                region={"left":0,"top":0,"width":U.GetSystemMetrics(0),"height":U.GetSystemMetrics(1)-56}
                last=None
                t=time.monotonic()
                while time.monotonic()-t < 9.0:
                    t0=now()
                    shot=d.grab(region)
                    t1=now()
                    im=Image.frombytes("RGB",shot.size,shot.bgra,"raw","BGRX")
                    changed=last is None or ImageChops.difference(im,last).getbbox()
                    path=None
                    if changed:
                        path=f"{name}-{len(frames):03d}.png"
                        if sum(1 for f in frames if f[2])<36:
                            images.append((path,im))
                        else:
                            path=None
                        last=im
                    frames.append([t0,t1,path])
                    ready.set()
        images=[]
        th=threading.Thread(target=record)
        th.start()
        assert ready.wait(8)
        time.sleep(.24)
        toggle(id)
        th.join()
        time.sleep(1.0)
        b.shot(name+"-end")
        (out/(name+".json")).write_text(json.dumps(frames))
        for path,im in images:im.save(out/path,compress_level=2)
        print(name,len(frames),len(images))
        toggle(id)
        time.sleep(3)
        b.front()
    try:
        until(b.endpoint,90,"endpoint")
        b.front()
        from bae_window import C
        print("DPI",b.scale())
        print(js(scene)[:500])
        time.sleep(6)
        b.shot("timeline")
        try:
            rows = [list(map(float, s.split()[1:])) for s in (out/"bae.txt").read_text(encoding="utf-8",errors="replace").splitlines() if s.startswith("TRACEBAR ")]
            if rows:
                a,z,y,scale=min(rows[-10:],key=lambda r:r[1]-r[0])
                print("one frame",a,z,y,scale)
                left,top=b.at_points((0,0))
                x=int(left+(z+1)*scale)
                y=int(top+y*scale)
                U.SetCursorPos(x,y)
                time.sleep(.5)
                U.mouse_event(2,0,0,0,0)
                time.sleep(.3)
                for step in (8,16,24,40,52,68,88,108):
                    U.SetCursorPos(x+step,y)
                    time.sleep(.15)
                U.mouse_event(4,0,0,0,0)
                time.sleep(.6)
                U.SetCursorPos(8,8)
                print("drag", x, y, js('app.project.item(1).layer(5).outPoint;')[:420])
                time.sleep(4)
                b.shot("drag")
        except Exception:
            traceback.print_exc()
        if os.getenv("PROBE_DOCKED"):
            print(js('var c=app.project.item(1);c.time=1;c.layer(1).selected=true;1;')[:200])
            time.sleep(1)
            for zoom in range(1,5):
                toggle("timeline.zoom_in")
                time.sleep(1.5)
                b.shot("zoom-"+str(zoom))

            for name,key in [("web","extension.cep."+b"com.example.stagger".hex()+".stagger"),("script","scriptui."+script.name.encode().hex()),("market","extension.cep."+b"com.example.panel-align".hex()+".panel-align")]:
                clip(name+"1",key)
            return
        for what, key in [
                          ("script","scriptui."+script.name.encode().hex()),
                          ("market","extension.cep."+b"com.example.panel-align".hex()+".panel-align"),("web","extension.cep."+b"com.example.stagger".hex()+".stagger")]:
            for n in (1,2):clip(f"{what}{n}",key)
    finally:
        b.process.terminate()
        b.process.wait(10)
        b.log.close()
        for line in (out/"bae.txt").read_text(encoding="utf-8",errors="replace").splitlines():
            if "TRACE" in line and "font=[]" not in line and " nested " not in line:print(line[:200])

if __name__=="__main__":
    assert os.environ.get("GITHUB_ACTIONS")=="true"
    if sys.argv[1]=="--instrument":
        probe()
    elif os.getenv("PROBE_ENGLISH"):
        from bae_window import C,U
        U.SetProcessDpiAwarenessContext(C.c_void_p(-4))
        from change_scale import scale
        saved=scale()
        try:
            print("DPI changed from",saved,"to",scale(150))
            time.sleep(2)
            go()
        finally:
            scale(saved)
    else:
        go()
