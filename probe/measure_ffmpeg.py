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
def compare(path):
    args=['ffmpeg','-hide_banner','-nostdin','-xerror','-i',path,'-map','0:v:0','-an']
    def logs(command):
        return subprocess.run(command,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,check=True).stderr.decode(errors='replace')
    info=logs(args+['-vf','showinfo','-f','null','-'])
    print(path.name,next((x for x in info.splitlines() if 'Video: h264' in x),'unknown stream'))
    frames=[line for line in info.splitlines() if 'showinfo' in line and 'pts_time:' in line and 'type:' in line]
    print('decoded',len(frames),'frames')
    assert len(frames)==50 and all('s:1920x1080' in f for f in frames)
    pts=[float(re.search(r'pts_time:\s*(\S+)',f)[1]) for f in frames]
    print('presentation seconds',pts[:4],pts[-3:])
    print('picture types',''.join(re.search(r'type:\s*(\w)',f)[1] for f in frames))
    assert all(abs(t-i/25)<0.0001 for i,t in enumerate(pts))
    try:
        table=subprocess.check_output(args+['-loglevel','error','-c:v','copy','-f','framecrc','-']).decode()
        rows=[line.split(',') for line in table.splitlines() if re.match(r'\s*\d+,',line)]
        assert len(rows)==50
        print('video payload Mbps',sum(int(r[4]) for r in rows)*8/2e6)
        print('packet time base and boundaries',[x for x in table.splitlines() if x.startswith('#tb')],rows[:2],rows[-2:])
    except (AssertionError,subprocess.CalledProcessError):
        print('framecrc unavailable, container Mbps incl overhead',path.stat().st_size*8/2e6)
    try:
        log=logs(args+['-c:v','copy','-bsf:v','trace_headers','-f','null','-'])
        for key in ('profile_idc','level_idc','entropy_coding_mode_flag'):
            print(key,set(re.findall(key+r'\s+[^=\n]+=\s*(\d+)',log)))
        q=[]
        base=26
        for field,n in re.findall(r'(pic_init_qp_minus26|slice_qp_delta)\s+[^=\n]+=\s*(-?\d+)',log):
            if field=='pic_init_qp_minus26':
                base=26+int(n)
            else:
                q.append(base+int(n))
        if q: print('H264 initial slice QP range',min(q),max(q),'mean',round(statistics.mean(q),3),'slices',len(q))
    except subprocess.CalledProcessError:
        print('trace_headers unavailable, cannot read PPS and QP')
    # Force the same HD matrix for every file. Honor the stream's range.
    conv='scale=in_color_matrix=bt709:out_range=full:flags=accurate_rnd+bilinear,format=gbrp'
    args=['ffmpeg','-nostdin','-v','error','-xerror','-i',path]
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
