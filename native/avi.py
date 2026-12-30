import av, os, wave
from pathlib import Path
from fractions import Fraction
os.chdir(os.environ["AVI_DIR"])
for file,n,fps,ch in (("long",790,Fraction(25),2),("ntsc",127,Fraction(30000,1001),2),("mono",61,Fraction(25),1)):
    with av.open(file+".avi") as c:
        v=c.streams.video[0]
        a=c.streams.audio[0]
        assert v.average_rate==fps and v.frames==n and a.channels==ch and a.sample_rate==48000
        assert a.codec_context.name=="pcm_s16le"
        pcm=b"".join(f.to_ndarray().astype("<i2").tobytes() for f in c.decode(audio=0))
    with wave.open(file+".wav","rb") as w:
        ref=w.readframes(w.getnframes())
        assert w.getnchannels()==ch and w.getsampwidth()==2 and w.getframerate()==48000
    delta=Fraction(len(pcm),ch*2*48000)-n/fps
    print(file,"video",n/fps,"audio",len(pcm)//(2*ch),"samples/ch, delta",float(delta*48000),"samples, identical",pcm==ref)
    assert abs(delta)<1/fps and pcm==ref
    with av.open(file+".avi") as c:
        for i in (0,n//2,n-1):
            v=c.streams.video[0]
            c.seek(int(i/fps/v.time_base),stream=v)
            f=next(f for f in c.decode(video=0) if round(f.pts*f.time_base*fps)>=i)
            assert (f.to_ndarray(format="rgb24")==i%251).all()
