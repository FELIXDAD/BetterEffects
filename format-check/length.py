import numpy as np
from pathlib import Path
import av
base=Path("mp3-out")
ref=np.fromfile(base/"expected.raw",dtype="<f4")
for path in sorted(base.glob("*.mp3")):
    rate,n,block=map(int,path.stem.split("-"))
    try:
        with av.open(str(path)) as c:
            s=c.streams.audio[0]
            assert s.channels==1 and s.sample_rate==rate
            a=np.concatenate([f.to_ndarray().reshape(-1) for f in c.decode(audio=0)])
        def lag(start,stop):
            target=ref[start:stop]
            corr=np.fft.irfft(np.fft.rfft(a,262144)*np.fft.rfft(target,262144).conj(),262144)[:len(a)]
            k=corr.argmax()
            return k-start,round(corr[k]/np.dot(target,target),3)
        begin=lag(0,1024)
        end=lag(n-1024,n)
        print(path.name,len(a),"delay",begin,"tail lag",end,"extra",len(a)-n-begin[0],"ok" if begin[0]==end[0] and end[1]>.5 else "lost")
    except Exception as e:
        print(path.name,repr(e))
