from pathlib import Path
import os,json,sys,subprocess as sp, imageio_ffmpeg as ff,re
exe=ff.get_ffmpeg_exe()
def report(path):
    t=path.read_text(errors='replace')
    print(path, t[-280:], flush=True)
if sys.argv[1]=='generate':
    for h in (1080,2160):
        for codec,lib in [('h264','libx264'),('hevc','libx265')]:
            dst=Path(f'{codec}-{h}.mp4')
            extras=['-x264-params','scenecut=0:open-gop=0:threads=2'] if codec=='h264' else ['-x265-params','scenecut=0:open-gop=0:pools=2:frame-threads=1:log-level=error','-tag:v','hvc1']
            sp.run([exe,'-nostdin','-hide_banner','-v','error','-n','-filter_threads','2','-f','lavfi','-i',f'testsrc2=size={h*16//9}x{h}:rate=30:duration=30','-an','-c:v',lib,'-threads','2','-preset','ultrafast','-crf','30','-bf','2','-g','60','-keyint_min','60','-pix_fmt','yuv420p',*extras,str(dst)],check=True,timeout=500)
            print(dst,dst.stat().st_size,flush=True)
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
            try:
                rc=sp.run([binary,'same_movie','--nocapture','--test-threads=1'],env=dict(os.environ,MOVIE=str(f)),stderr=sp.STDOUT,stdout=log,timeout=360).returncode
                if rc==0:good+=1
            except sp.TimeoutExpired:
                log.write(b'TIMEOUT')
        report(dst)
    if good==0:raise SystemExit(2)
