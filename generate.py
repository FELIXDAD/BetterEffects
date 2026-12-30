from pathlib import Path
import os,json,sys,subprocess as sp, imageio_ffmpeg as ff,re
exe=ff.get_ffmpeg_exe()
def report(path):
    t=path.read_text(errors='replace')
    print(path, t[-280:], flush=True)
if sys.argv[1]=='generate':
    for h in (2160,):
        for codec,lib in [('h264','libx264'),('hevc','libx265')]:
            if sys.platform=="win32" and codec=="hevc":continue
            dst=Path(f'{codec}-{h}.mp4')
            extras=['-x264-params','scenecut=0:open-gop=0:threads=2'] if codec=='h264' else ['-x265-params','scenecut=0:open-gop=0:pools=2:frame-threads=1:log-level=error','-tag:v','hvc1']
            sp.run([exe,'-nostdin','-hide_banner','-v','error','-n','-filter_threads','2','-f','lavfi','-i',f'testsrc2=size={h*16//9}x{h}:rate=30:duration=30','-an','-c:v',lib,'-threads','2','-preset','ultrafast','-crf','30','-bf','2','-g','60','-keyint_min','60','-pix_fmt','yuv420p',*extras,str(dst)],check=True,timeout=500)
            print(dst,dst.stat().st_size,flush=True)
            sp.run([exe,'-nostdin','-hide_banner','-v','error','-n','-filter_threads','2','-f','lavfi','-i',f'testsrc2=size={h*16//9}x{h}:rate=30:duration=30,hflip','-an','-c:v',lib,'-threads','2','-preset','ultrafast','-crf','30','-bf','2','-g','60','-keyint_min','60','-pix_fmt','yuv420p',*extras,'other-'+dst.name],check=True,timeout=500)
