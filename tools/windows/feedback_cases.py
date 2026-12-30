"""Small independent inputs for the desktop probe. No user projects or media."""
import json
import os
from pathlib import Path
import struct
import subprocess
import wave
import zlib

def png(path, rgb):
    def chunk(tag, b):
        return struct.pack(">I", len(b)) + tag + b + struct.pack(">I", zlib.crc32(tag+b))
    stream = zlib.compressobj(1)
    row = b"\0" + bytes(rgb)*3840
    data = b"".join(stream.compress(row) for _ in range(2160)) + stream.flush()
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR",struct.pack(">IIBBBBB",3840,2160,8,2,0,0,0)) +
                     chunk(b"IDAT",data) + chunk(b"IEND",b""))

def inputs(root, kind, ffmpeg="ffmpeg"):
    root.mkdir(exist_ok=True,parents=True)
    records, remove = [], []
    if kind == "B":
        video = root / "master.mp4"
        subprocess.run([ffmpeg, "-nostdin","-loglevel","error","-f","lavfi","-i","color=c=red:size=3840x2160:rate=30",
                        "-frames:v","5","-c:v","libx265","-preset","ultrafast","-tag:v","hvc1","-pix_fmt","yuv420p",
                        "-x265-params","pools=2:frame-threads=1:log-level=error",str(video)],check=True)
        for k in range(2):
            png(root / f"master{k}.png", [15,90+k*90,115])
        for i in range(200):
            sequence = i % 2 == 1
            base = f"clip{i:03}"
            files = [root/f"{base}_{j:04}.png" for j in range(2)] if sequence else [root/(base+".mp4")]
            for k, item in enumerate(files):
                os.link(root/f"master{k}.png" if sequence else video, item)
            records.append([files[0].as_posix(),sequence])
            if i>=100:
                remove.extend(files)
    if kind == "D":
        psd = root/"plate.psd"
        with psd.open("wb") as stream:
            stream.write(struct.pack(">4sH6xHIIHHIIIH", b"8BPS", 1, 3, 6144, 8192, 8, 3, 0, 0, 0, 0))
            for c in (50,100,150):
                for _ in range(48):
                    stream.write(bytes([c])*(1<<20))
        records.append([psd.as_posix(),False])
    if kind == "E":
        sound = root/"noise.wav"
        with wave.open(str(sound),"wb") as out:
            out.setparams((2,2,48000,0,"NONE",""))
            for _ in range(120):
                out.writeframes(os.urandom(48000*4))
        records.append([sound.as_posix(),False])
    return records,remove

def project(kind, file, records, plugins=True):
    make = """var c=app.project.items.addComp("BenchTarget",640,360,1,120,30);
    """
    if kind == "B":
        make="""var c=app.project.item(1);
        for (var j=1;j<=app.project.numItems;j++)if(app.project.item(j) instanceof CompItem)c=app.project.item(j);
        for(var i=1;i<=c.numLayers;i++)c.layer(i).startTime=(i-1)*0.25;
        """
    elif kind == "A":
        make += """
        var found = ["ADBE AutoColor","ADBE AutoContrast","ADBE AutoLevels","ADBE Box Blur2","ADBE Broadcast Colors",
          "ADBE Change To Color","ADBE Change Color","ADBE Channel Blur","ADBE Color Balance 2","ADBE Color Emboss",
          "ADBE Drop Shadow","ADBE Exposure2","ADBE Fill","ADBE Invert","ADBE Gaussian Blur 2","ADBE Pro Levels2",
          "ADBE Brightness & Contrast 2","ADBE Sharpen","ADBE Tint","ADBE Noise2"], chosen = [];
        function apply(name) {
          var s=c.layers.addSolid([0.3,0.2,0.1],"Test"+chosen.length,48,48,1,120);
          s.transform.position.setValue([40+60*(chosen.length%10), 40+75*Math.floor(chosen.length/10)]);
          s.property("Effects").addProperty(name);
          chosen.push(name);
        }
        for(var i=0;i<found.length && chosen.length<20;i++)apply(found[i]);
        if(chosen.length!=20)throw Error("Not enough builtins");
        """
        if plugins:
            make += 'for(var i=0;i<20;i++)apply("ProbeEffect"+i);'
    elif kind == "C":
        make += """
        var families = app.fonts.allFonts;
        if(families.length<30)throw Error("Waiting for installed fonts");
        for (var i=0;i<60;i++) {
          var l=c.layers.addText("Sample "+i);
          var t=l.property("ADBE Text Properties").property("ADBE Text Document");
          var v=t.value; v.font=i<30?families[i][0].postScriptName:"UnavailableProbe"+i;
          v.fontSize=14; t.setValue(v);
          l.transform.position.setValue([10+145*(i%4),20+22*Math.floor(i/4)]);
        }
        """
    else:
        make += "var files="+json.dumps(records)+";\n"+"""
        for(var i=0;i<files.length;i++){
          var io=new ImportOptions(new File(files[i][0])); io.sequence=files[i][1];
          var item=app.project.importFile(io);
          var layer=c.layers.add(item);
          if(files.length>1)layer.startTime=i*0.25;
        }
        """
    return make + 'app.project.save(new File('+json.dumps(file.as_posix())+')); "saved:"+c.numLayers;'

def clips(records):
    # These are generated, so their metadata is known. Importing the fixture
    # itself should not warm up any decoders we are about to measure.
    def attr(name,value):
        return {"type":name, "value":value}
    files=[]
    for path,seq in records:
        attrs = dict(kind=attr("enum", "sequence" if seq else "footage"), width=attr("int",3840),height=attr("int",2160),
                     has_video=attr("bool",True),has_audio=attr("bool",False),pixel_aspect=attr("float",1.0),
                     frame_rate=attr("frame_rate",dict(num=30,den=1)),duration=attr("time",(2 if seq else 5)*23520000))
        if seq:
            attrs["sequence:pattern"]=attr("string", Path(path).name.replace("_0000","_####"))
            attrs["sequence:first_frame"]=attr("int",0)
        files.append(dict(path=path,attrs=attrs))
    return dict(comp="/comps/BenchTarget", files=files)
