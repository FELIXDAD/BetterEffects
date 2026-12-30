from pathlib import Path
import os,json,sys,subprocess as sp, imageio_ffmpeg as ff,re
exe=ff.get_ffmpeg_exe()
def report(path):
    t=path.read_text(errors='replace')
    print(path, t[-280:], flush=True)
if sys.argv[1]=='generate':
    for h in (1080,2160):
        for codec,lib in [('h264','libx264'),('hevc','libx265')]:
            if sys.platform=="win32" and codec=="hevc":continue
            dst=Path(f'{codec}-{h}.mp4')
            extras=['-x264-params','scenecut=0:open-gop=0:threads=2'] if codec=='h264' else ['-x265-params','scenecut=0:open-gop=0:pools=2:frame-threads=1:log-level=error','-tag:v','hvc1']
            sp.run([exe,'-nostdin','-hide_banner','-v','error','-n','-filter_threads','2','-f','lavfi','-i',f'testsrc2=size={h*16//9}x{h}:rate=30:duration=30','-an','-c:v',lib,'-threads','2','-preset','ultrafast','-crf','30','-bf','2','-g','60','-keyint_min','60','-pix_fmt','yuv420p',*extras,str(dst)],check=True,timeout=500)
            print(dst,dst.stat().st_size,flush=True)
elif sys.argv[1]=="verify":
    for f in sorted(Path('.').glob('*.mp4')):
        def hashes(prefix):
            lines=Path(f'results/{prefix}-{f.stem}.txt').read_text(errors="replace").splitlines()
            assert sum(x.startswith('MEASURE') for x in lines)==72,f
            return sorted(x for x in lines if x.startswith("CHECK "))
        a,b=hashes("base"),hashes("fixed")
        assert a==b and len(a)>60,(f,len(a),len(b),sorted(set(a)^set(b))[:6])
        print(f,len(a),"checks matched")
else:
    name=sys.argv[1]
    build=Path(f'results/{name}-build.txt')
    with build.open('w') as log:
        proc=sp.run(['cargo','test','--locked','-p','bae-media','--test','video_probe','--no-run','--message-format=json-render-diagnostics'],stderr=log,stdout=sp.PIPE,text=True)
    if proc.returncode:
        report(build)
        raise SystemExit(1)
    binary=next(k['executable'] for k in map(json.loads,proc.stdout.splitlines()) if k.get('executable') and k['target']['name']=='video_probe')
    good=0
    for f in sorted(Path('.').glob('*.mp4')):
        dst=Path('results')/(name+'-'+f.stem+'.txt')
        with dst.open('wb') as log:
            import time,psutil
            child=sp.Popen([binary,'same_movie','--nocapture','--test-threads=1'],env=dict(os.environ,MOVIE=str(f),ORDER=name),stderr=sp.STDOUT,stdout=log)
            rss=0
            reader=psutil.Process(child.pid)
            deadline=time.monotonic()+360
            while child.poll() is None:
                try: rss=max(rss,reader.memory_info().rss)
                except psutil.NoSuchProcess:break
                if time.monotonic()>deadline:
                    child.kill()
                    log.write(b'TIMEOUT')
                    break
                time.sleep(.025)
            if child.wait()==0:good+=1
            log.write(f'\nRSS {rss}\n'.encode())
        report(dst)
    if good!=len(list(Path('.').glob('*.mp4'))) or good<2:raise SystemExit(2)
