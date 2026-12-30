import numpy as np
from pathlib import Path
import av, os
base=Path(os.environ["AUDIO_FILES"])
expected=np.fromfile(base/"expected.raw",dtype="<f4")
def check(path):
    with av.open(str(path)) as c:
        assert len(c.streams.audio)==1 and not c.streams.video
        s=c.streams.audio[0]
        ch=int(path.name[0])
        assert s.sample_rate==48000 and s.channels==ch
        assert s.codec_context.name.removesuffix("float")=={".wav":"pcm_s16le",".aiff":"pcm_s16be",".m4a":"aac",".mp3":"mp3"}[path.suffix]
        chunks=[]
        for frame in c.decode(audio=0):
            a=frame.to_ndarray()
            a=(a[0] if frame.format.is_planar else a.reshape((-1,ch))[:,0])
            chunks.append(a.astype("float32")/32768 if a.dtype==np.int16 else a)
        pcm=np.concatenate(chunks)
        corr=np.fft.irfft(np.fft.rfft(pcm,131072)*np.fft.rfft(expected,131072).conj(),131072)
        lead=int(corr.argmax())
        if lead>65536:lead-=131072
        tail=len(pcm)-len(expected)-lead
        print(path.name,s.codec_context.name,s.bit_rate,"decoded",len(pcm),"expected",len(expected),"delta",len(pcm)-len(expected),"start",lead,"tail",tail)
        if path.suffix in (".aiff",".wav"):
            assert lead==tail==0
            assert np.max(np.abs(pcm-expected))<=1/32768
        else:
            assert abs(lead)<=4096 and abs(tail)<=4096
            assert corr.max()/np.dot(expected,expected) > .5
            if path.suffix==".mp3":
                rate=path.stem.split("-")[1]
                target=(128 if ch==1 else 320) if rate=="default" else int(rate)
                assert abs(s.bit_rate/1000-target)<1
bad=[]
for path in sorted(base.iterdir()):
    if path.suffix in (".m4a",".mp3"):
        try: check(path)
        except Exception as e:
            print("error",path.name,repr(e),flush=True)
            bad.append(path.name)
assert not bad and len(list(base.glob("*.m4a")))>0,bad
