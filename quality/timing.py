import json,subprocess
import numpy as np
from pathlib import Path
def run(*a):return subprocess.check_output(a)
def decode(p,*args):
    return run('ffmpeg','-nostdin','-v','error','-xerror','-i',p,*args,'-')
def streams(p):
    data=json.loads(run('ffprobe','-v','error','-show_entries','stream=codec_name,profile,width,height,nb_frames,start_time,duration,has_b_frames,avg_frame_rate,sample_rate,channels','-of','json',p))
    print(p,data['streams'])
    return data['streams']
errors=[]
for tag in ['before','after']:
    p=tag+'-2160.mp4'
    s,=streams(p)
    assert (s['width'],s['height'],int(s['nb_frames']))==(3840,2160,50)
    assert len(decode(p,'-an','-vf','scale=1:1,format=gray','-fps_mode','passthrough','-f','rawvideo'))==50
    p=tag+'-1080.mp4'
    video,audio=sorted(streams(p),key=lambda s:s['codec_name'],reverse=True)
    pixels=np.frombuffer(decode(p,'-an','-vf','crop=64:64:16:16,scale=1:1,format=gray','-fps_mode','passthrough','-f','rawvideo'),np.uint8)
    hits=np.where(pixels>160)[0]
    raw=np.frombuffer(decode(p,'-vn','-ac','2','-ar','48000','-f','f32le'),'<f4').reshape(-1,2)
    ref=np.fromfile(tag+'.f32',dtype='<f4')
    print(tag,'picture count',len(pixels),'white frames',hits,'audio samples/ch',len(raw))
    assert hits.tolist()==[1,48] and len(pixels)==50
    assert audio['codec_name']=='aac' and int(audio['sample_rate'])==48000
    for ch in [0,1]:
        cc=np.correlate(raw[:,ch],ref)
        for f in hits:
            expected=round(float(video['start_time'])*48000)+int(f)*1920
            offset=max(0,expected-3600)
            k=offset+np.argmax(cc[offset:expected+3600])
            strength=cc[k]/np.dot(ref,ref)
            delay=round(float(audio['start_time'])*48000)+k-expected
            errors.append((tag,ch,int(f),int(delay),float(strength)))
            print('SYNC',tag,'ch',ch,'frame',f,'pulse',k,'delay samples',delay,'ms',round(delay/48,3),'cross-correlation',round(float(strength),3))
    assert abs(float(video['duration'])-2)<.00001
for (_,ch,f,d,s),(tag,ch2,f2,d2,s2) in zip(errors[:4],errors[4:]):
    assert ch==ch2 and f==f2 and min(s,s2)>.4 and abs(d2-d)<=1 and abs(d2)<1920
