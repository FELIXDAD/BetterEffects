import json, os, sys, time, wave, struct, math, subprocess, traceback
from imageio_ffmpeg import get_ffmpeg_exe
from PIL import Image, ImageDraw, ImageGrab, ImageStat
from bae_window import Bae, until, click, HOME_NEW_PROJECT, write
from use_mouse import Mouse
from press_keys import press

def run(lang):
    os.environ["BAE_LANG"] = lang
    dest = os.path.abspath("shots/"+lang)
    os.makedirs(dest, exist_ok=True)
    files = []
    for i, color in enumerate(["#293c76", "#2c7267", "#70402d", "#62346a"]):
        im = Image.new("RGBA", (320,180), color if i else (0,0,0,0))
        ImageDraw.Draw(im).ellipse((70+i*9, 26, 192+i*9, 148), fill="#ffc650")
        path = os.path.join(dest, f"Sample{i}.png")
        im.save(path)
        files.append(path.replace("\\","/"))
    sound = os.path.join(dest,"Audio.wav")
    with wave.open(sound,"wb") as w:
        w.setparams((1,2,24000,24000,"NONE","not compressed"))
        w.writeframes(b"".join(struct.pack("<h",int(24000*math.sin(n/12)*math.cos(n/1600))) for n in range(24000)))
    files.append(sound.replace("\\","/"))
    movie = os.path.join(dest, "Clip.mov")
    rgb = b"".join(bytes((8*n, 64, 230-6*n))*96*54 for n in range(30))
    subprocess.run([get_ffmpeg_exe(), "-loglevel","error","-f","rawvideo","-pix_fmt","rgb24","-s","96x54","-r","30","-i","pipe:0","-c:v","qtrle","-pix_fmt","argb",movie],input=rgb,check=True)
    files.append(movie.replace("\\","/"))
    exe=os.path.abspath(sys.argv[1])
    settings={"previews.cache_frames_when_idle":False,"startup_repair.enable_home_screen":False}
    b=Bae(exe,dest,settings)
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        b.prepared(180)
        b.front()
        d=Mouse(b,files[0])
        made=d.script("""
        var files=%s;
        var folder=app.project.items.addFolder("A-Shots");
        for (var i=0;i<files.length;i++) {
          var shot=app.project.importFile(new ImportOptions(new File(files[i])));
          shot.name= i===5 ? "Clip" : "Sample"+i;
          if(i<2)shot.parentFolder=folder;
        }
        var c=app.project.items.addComp("Demo",320,180,1,2,25);
        var s=c.layers.addSolid([0.08,0.38,0.64],"Ocean",240,132,1,2);
        c.openInViewer();
        "setup done";
        """ % json.dumps(files))
        print(made[:300],flush=True)
        assert "setup done" in made
        d.settle()
        def tap(pattern,times=1):
            d.hand.click(d.middle(pattern),times=times)
            d.settle()
        try:
            tap("^(Icon View|图标视图)$")
            size=d.middle("^(Icon Size|图标大小)$")
            time.sleep(5)
            b.shot("grid")
            left,top,right,bottom=d.rect("^(Icon Size|图标大小)$")
            d.hand.drag(size,(left+6,size[1]))
            d.settle()
            b.shot("small")
            l,t,r,bot=d.rect("^Clip$")
            def sample(fraction, title):
                center = int((l+r)*.5), int(t+(r-l)*.25)
                d.hand.go((l+(r-l)*fraction,center[1]))
                time.sleep(4)
                d.settle()
                b.shot(title)
                x,y=center
                return ImageStat.Stat(ImageGrab.grab((x-5,y-5,x+5,y+5))).median
            early=sample(.15,"video_early")
            late=sample(.85,"video_late")
            print(lang,"video samples", early,late,flush=True)
            assert late[0] > early[0]+40, (early,late)
            project = "^(Project|项目)$"
            def flatten():
                d.hand.click(d.middle(project,which=0),button="right")
                d.settle()
                d.hand.click(d.middle("^(Flatten All|全部摊平)$",which=-1))
                d.settle()
            flatten()
            d.middle("^Sample0$")
            assert not d.rects("^A-Shots$")
            b.shot("flat")
            d.hand.click(d.middle(project,which=-1))
            d.settle()
            d.middle("^A-Shots$")
            tap("^A-Shots$",2)
            d.middle("^Sample0$")
            tap("^Sample0$")
            press("Right")
            d.settle()
            b.shot("inside")
            d.hand.wheel(d.middle("^Sample1$"),4,keys=["Ctrl"])
            d.settle()
            b.shot("zoom")
            # The breadcrumb is below the Project tab.
            d.hand.click(d.middle("^(Project|项目)$",which=-1))
            d.settle()
            d.middle("^A-Shots$")
            b.shot("back")
            d.hand.click((left+5,size[1]))
            d.settle()
            tap("^Sample2$")
            d.hand.click(d.middle("^Sample3$"),keys=("Ctrl",))
            d.settle()
            b.shot("multiple")
            d.hand.drag(d.middle("^Sample3$"),d.middle("^A-Shots$"))
            d.settle()
            b.shot("moved")
            assert not d.rects("^Sample2$") and not d.rects("^Sample3$")
            tap("^A-Shots$",2)
            d.middle("^Sample2$")
            tap("^Sample3$")
            press("Enter")
            d.settle()
            press("Ctrl+A")
            write("Sunset")
            press("Enter")
            d.settle()
            d.middle("^Sunset$")
            b.shot("rename")
            x,y=d.middle("^.*“Ocean”$")
            d.hand.drag(d.middle("^Sample2$"),(x,y-6))
            d.settle()
            d.middle("^.*“Sample2”$")
            b.shot("timeline")
            tap("^(List View|列表视图)$")
            d.middle("^(Icon View|图标视图)$")
            b.shot("list")
        except Exception:
            failed.append(lang+"_grid")
            traceback.print_exc()
            b.shot("failed_grid")
            print("Visible controls", [n[0] for n in d.panels.read() if n[1] < 420][:160],flush=True)
            press("Esc")
            d.settle()
        try:
            built = d.script("""
            var inner = app.project.items.addComp("NestedFilm",320,180,1,2,25);
            inner.layers.addSolid([1,0.2,0.2],"Ruby",72,72,1,2);
            var film = app.project.items.addComp("FinalFilm",320,180,1,2,25);
            var inst = film.layers.add(inner);
            inst.name = "SelectedInstance";
            film.openInViewer();
            "nested";
            """)
            assert "nested" in built, built[:300]
            d.settle()
            tap("^.*“SelectedInstance”$")
            b.shot("before")
            press("Ctrl+Shift+G")
            d.settle()
            b.shot("expanded")
            d.middle("^.*“Ruby”$")
            press("Ctrl+Z")
            d.settle()
            b.shot("undo")
            d.middle("^.*“SelectedInstance”$")
            result=d.script('app.project.activeItem.layer(1).opacity.setValue(50); "warning scene";')
            assert "warning scene" in result, result[:250]
            tap("^.*“SelectedInstance”$")
            press("Ctrl+Shift+G")
            d.settle()
            proceed="^(Un-precompose Anyway|仍然解开)$"
            d.middle(proceed)
            b.shot("warning")
            press("Enter")
            d.settle()
            assert not d.rects(proceed)
            tap("^.*“SelectedInstance”$")
            press("Ctrl+Shift+G")
            d.settle()
            tap(proceed)
            d.middle("^.*“Ruby”$")
            b.shot("accepted")
            press("Ctrl+Z")
            d.settle()
            d.middle("^.*“SelectedInstance”$")
            b.shot("restored")
        except Exception:
            failed.append(lang+"_expansion")
            traceback.print_exc()
            b.shot("failed_expansion")
            print("Visible controls", [n[0] for n in d.panels.read() if n[1] < 420][:160],flush=True)
            press("Esc")
            d.settle()
        if d.rects("^(Icon View|图标视图)$"):
            tap("^(Icon View|图标视图)$")
        d.middle("^(Icon Size|图标大小)$")
        d.settle()
        b.shot("before_quit")
        d.script("app.project.close(CloseOptions.DO_NOT_SAVE_CHANGES); app.quit(); 1")
        b.process.wait(timeout=45)
        b.log.close()
        old_home=b.home
        n=b.shots
        b=Bae(exe,dest,settings,home=old_home)
        b.shots=n
        until(b.endpoint,90,"reopened endpoint")
        b.prepared(180)
        b.front()
        d=Mouse(b,files[0])
        d.script('var c=app.project.items.addComp("Reopened",320,180,1,2,25); c.openInViewer(); 1')
        d.settle()
        d.middle("^(Icon Size|图标大小)$")
        d.middle("^(List View|列表视图)$")
        b.shot("reopened")
    except Exception:
        if "d" in locals(): print("Visible controls", [n[0] for n in d.panels.read() if n[1] < 420][:160],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

failed=[]
for lang in ["en","zh"]:
    try:
        run(lang)
    except Exception:
        failed.append(lang)
        traceback.print_exc()
assert not failed, failed
