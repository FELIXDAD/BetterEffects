"""Read the 50-frame chart and clip(s) with FFmpeg. Never writes to the inputs."""
from pathlib import Path
import json, math, re, statistics, subprocess, sys
from itertools import groupby

src=Path(__file__).resolve().parent/'source'/'grain-%04d.png'
w,h=1920,1080
lo=bytes((n*n)&255 for n in range(256))
hi=bytes((n*n)>>8 for n in range(256))
def energy(b):
    return sum(b.translate(lo))+256*sum(b.translate(hi))
def quant(path,stream,packets):
    q=[]
    if stream['codec_name']=='h264':
        log=subprocess.run(['ffmpeg','-hide_banner','-loglevel','info','-i',path,'-map','0:v:0','-c:v','copy','-bsf:v','trace_headers','-f','null','-'],capture_output=True,check=True).stderr.decode(errors='replace')
        print("entropy_coding_mode_flag",set(re.findall(r'entropy_coding_mode_flag\s+[^=\n]+=\s*(\d+)',log)))
        print('picture types',subprocess.check_output(['ffprobe','-v','error','-select_streams','v:0','-show_entries','frame=pict_type','-of','csv=p=0',path]).decode().replace('\n','').replace('\r',''))
        base=26
        for field,n in re.findall(r'(pic_init_qp_minus26|slice_qp_delta)\s+[^=\n]+=\s*(-?\d+)',log):
            if field=='pic_init_qp_minus26':
                base=26+int(n)
            else:
                q.append(base+int(n))
        metric='H264 initial slice QP'
    else:
        metric='ProRes slice quantizer index'
        with path.open('rb') as f:
            for pkt in packets:
                f.seek(int(pkt['pos']))
                b=f.read(int(pkt['size']))
                assert b[4:8]==b'icpf'
                off=8+int.from_bytes(b[8:10],'big')
                pic=b[off:]
                step=1<<((pic[7]>>4)&3)
                count=((w//16)//step+bin((w//16)%step).count('1'))*((h+15)//16)
                at=pic[0]>>3
                p=at+2*count
                for j in range(at,p,2):
                    q.append(pic[p+1])
                    p+=int.from_bytes(pic[j:j+2],'big')
    print(metric, 'range', (min(q),max(q)), 'mean', round(statistics.mean(q),3),'slices',len(q)) if q else print(metric,'unavailable')
def compare(path):
    info=json.loads(subprocess.check_output(['ffprobe','-v','error','-select_streams','v:0','-show_entries','stream=codec_name,codec_tag_string,profile,level,pix_fmt,color_range,color_space,color_transfer,width,height,avg_frame_rate,duration,start_time,has_b_frames:packet=size,pos,flags,pts_time,dts_time','-of','json',path]))
    stream=info['streams'][0]
    packets=info['packets']
    print(path.name,stream,'frames',len(packets),'keyframes',sum('K' in p['flags'] for p in packets),'Mbps',sum(int(p['size']) for p in packets)*8/float(stream['duration'])/1e6,flush=True)
    assert len(packets)==50 and (stream['width'],stream['height'])==(w,h)
    print("first & last packets", packets[:4], packets[-3:])
    quant(path,stream,packets)
    # Force the same HD matrix for every file. Honor the stream's range.
    conv='scale=in_color_matrix=bt709:out_range=full:flags=accurate_rnd+bilinear,format=gbrp'
    args=['ffmpeg','-nostdin','-v','error','-i',path]
    # One row in the dark ramp on every frame, green plane (neutral source).
    rows=subprocess.check_output(args+['-vf',conv+',crop=1920:1:0:90,extractplanes=g','-f','rawvideo','-'])
    assert len(rows)==50*w,len(rows)
    def plateaus(row):
        return max(sum(1 for _ in vals) for _,vals in groupby(row))
    def report(rows):
        return [round(statistics.mean(v),3) for v in zip(*[(len(set(r)),plateaus(r),sum(abs(a-b)>1 for a,b in zip(r,r[1:]))) for r in rows])]
    print('dark G [8,63] mean levels / longest plateau / adjacent jumps >1',
          report([rows[i:i+w] for i in range(0,len(rows),w)]),'source',report([bytes(8+x*56//w for x in range(w))]))
    filt='[0:v]setpts=PTS-STARTPTS,'+conv+'[v];[1:v]format=gbrp[ref];[v][ref]blend=all_mode=difference:shortest=1'
    cmd=args+['-framerate','25','-i',str(src),'-filter_complex',filt,'-pix_fmt','gbrp','-f','rawvideo','-']
    plane=w*h
    band=w*180
    totals=[0]*6
    with subprocess.Popen(cmd,stdout=subprocess.PIPE) as proc:
        for i in range(50):
            frame=proc.stdout.read(3*plane)
            assert len(frame)==3*plane,(i,len(frame))
            for j in range(3):
                for k in range(6):
                    a=j*plane+k*band
                    totals[k]+=energy(frame[a:a+band])
        assert proc.stdout.read()==b'' and proc.wait()==0
    def psnr(sse,n):
        return round(10*math.log10(255**2*n/sse),3) if sse else 'inf'
    print('RGB PSNR dB, all/dark/ramp/low/medium/high grain/colors',psnr(sum(totals),150*plane),[psnr(v,150*band) for v in totals],flush=True)

for filename in sys.argv[1:]:
    compare(Path(filename))
