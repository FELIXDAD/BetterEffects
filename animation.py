from pathlib import Path
from PIL import Image, ImageDraw, ImageSequence
import os, sys
p=Path(os.environ['ANIMATION_DIR'])
p.mkdir(exist_ok=True)
if len(sys.argv)==1:
    frames=[]
    for i,c in enumerate(['red','green','blue','orange']):
        im=Image.new('RGBA',(96,64))
        ImageDraw.Draw(im).rectangle([10*i,8,35+10*i,48],c)
        frames.append(im)
    frames[0].save(p/'motion.webp',save_all=True,append_images=frames[1:],lossless=True,duration=[40,80,120,160],loop=0)
    for n,f in enumerate(ImageSequence.Iterator(Image.open(p/'motion.webp'))):
        (p/f'{n}.raw').write_bytes(f.convert('RGBA').tobytes())
else:
    im=Image.open(p/'check.gif')
    assert im.n_frames==24 and im.info['loop']==2 and im.size==(96,64)
    elapsed=0
    for i,f in enumerate(ImageSequence.Iterator(im)):
        elapsed+=f.info['duration']
        assert abs(elapsed-(i+1)*1000/24)<=5
        a=f.convert('RGBA').tobytes()
        b=(p/f'{i//6}.raw').read_bytes()
        assert a==b, (i,sum(aa!=bb for aa,bb in zip(a,b)))
    print('GIF 24 frames, 147456 pixels exact, duration',elapsed,'ms, plays 3')
    ramp=Image.open(p/'ramp.gif')
    assert 'loop' not in ramp.info
    samples=ramp.convert('RGB').tobytes()
    errors=[abs(samples[3*i+c]-v) for i in range(65536) for c,v in enumerate((i>>8,i&255,128))]
    print('Ramp RGB MAE',sum(errors)/len(errors),'max',max(errors))
    assert sum(errors)/len(errors)<10

    old=Image.open(p/'whole.gif')
    new=Image.open(p/'patches.gif')
    assert old.n_frames==new.n_frames==30
    total=0
    for i in range(30):
        old.seek(i);new.seek(i)
        assert new.info['duration']>=20
        total+=new.info['duration']
        assert old.convert('RGBA').tobytes()==new.convert('RGBA').tobytes(), i
    assert total==1000
    print('384 x 216 x 30 identical frame pixels at 60->30 fps; 1000ms', (p/'whole.gif').stat().st_size, '->', (p/'patches.gif').stat().st_size)
    assert (p/'patches.gif').stat().st_size<(p/'whole.gif').stat().st_size
