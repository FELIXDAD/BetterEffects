import json, os, sys, time, wave, struct, math
from PIL import Image, ImageDraw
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
    b=Bae(os.path.abspath(sys.argv[1]),dest,{"previews.cache_frames_when_idle":False})
    try:
        until(b.endpoint,90,"endpoint")
        time.sleep(6)
        b.front()
        click(*b.at_points(HOME_NEW_PROJECT))
        time.sleep(4)
        b.prepared(180)
        b.front()
        d=Mouse(b,files[0])
        made=d.script("""
        var files=%s;
        var folder=app.project.items.addFolder("A-Shots");
        for (var i=0;i<files.length;i++) {
          var shot=app.project.importFile(new ImportOptions(new File(files[i])));
          shot.name="Sample"+i;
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
        tap("^(Icon View|图标视图)$")
        size=d.middle("^(Icon Size|图标大小)$")
        time.sleep(5)
        b.shot("grid")
        left,top,right,bottom=d.rect("^(Icon Size|图标大小)$")
        d.hand.drag(size,(left+6,size[1]))
        d.settle()
        b.shot("small")
        tap("^A-Shots$",2)
        d.middle("^Sample0$")
        tap("^Sample0$")
        press("Right")
        d.settle()
        b.shot("inside")
        d.hand.wheel(d.middle("^Sample1$"),2,keys=["Ctrl"])
        d.settle()
        b.shot("zoom")
        # The breadcrumb is below the Project tab.
        d.hand.click(d.middle("^(Project|项目)$",which=-1))
        d.settle()
        d.middle("^A-Shots$")
        b.shot("back")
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
    except Exception:
        if "d" in locals(): print("Visible controls", [n[0] for n in d.panels.read() if n[1] < 420][:160],flush=True)
        raise
    finally:
        b.shot("last")
        b.process.kill()
        b.process.wait()

for lang in ["en","zh"]:
    run(lang)
