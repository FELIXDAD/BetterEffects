from pathlib import Path
import sys, os, subprocess as sp, time, json, shutil, traceback, hashlib
os.environ['PYTHONUTF8']='1'
root=Path.cwd()
tmp=Path(os.environ['RUNNER_TEMP'])
results=root/'results'
results.mkdir(exist_ok=True)
windows=sys.platform.startswith('win')
cpu=['--features','bae-gpu/vulkan'] if not windows else []
app=root/('target/debug/bae.exe' if windows else 'target/debug/bae')
cases=tmp/'cases'
cases.mkdir(exist_ok=True)
errors=[]

def logcmd(name, args, wait=3600, check=True, **kw):
    print(name,args[:4],flush=True)
    env={**os.environ,'BAE_HOME':str(tmp/('home-'+name)),**kw}
    Path(env['BAE_HOME']).mkdir(exist_ok=True)
    file=results/(name+'.log')
    with file.open('wb') as out:
        try:
            rc=sp.run(args,env=env,stdout=out,stderr=sp.STDOUT,timeout=wait).returncode
        except sp.TimeoutExpired:
            rc=-1
    data=file.read_text(errors='replace',encoding='utf-8')
    print(name,rc,data[-1800:],flush=True)
    if rc!=0 and check:errors.append(name)
    return rc

def rust_test(v):
    flags=['-p','bae-shell','-p','bae','-p','bae-ui-motion','-p','bae-platform','--lib','--test','size'] if windows else ['-p','bae-shell',*cpu,'--lib']
    with (tmp/'build.json').open('wb') as out, (results/(v+'-build.log')).open('wb') as err:
        code=sp.run(['cargo','test','--locked',*flags,'--no-run','--message-format=json'],stdout=out,stderr=err).returncode
    exe={}
    with (results/(v+'-errors.log')).open('w',encoding='utf-8') as err:
        for record in (tmp/'build.json').read_text(encoding='utf-8',errors='replace').splitlines():
            obj=json.loads(record)
            if obj.get('executable'):
                exe[obj['target']['name']]=obj['executable']
            if obj.get('message',{}).get('level')=='error':
                err.write(obj['message']['rendered']+'\n')
    print('executables',exe)
    if code or 'bae_shell' not in exe:
        print((results/(v+'-errors.log')).read_text(encoding='utf-8')[:3000])
        errors.append(v+'-build')
        return
    return exe

def profile(v,exe):
    for case in os.getenv('BAE_CASES','small sim16 sim32 keys layers paint large movies opaque state' if windows else ('movies state' if v=='after' else 'movies')).split():
        path=cases/('small.aep' if case.startswith('sim') else case+'.aep')
        extra={'BAE_MEMORY_PROJECT':str(path)}
        if not path.is_file() and logcmd('generate-'+case,[exe,'project_memory::generate_case','--ignored','--nocapture'],300,**extra): continue
        if case.startswith('sim'):
            extra['BAE_MEMORY_SIM']=case[3:]
        if not path.is_file():
            errors.append(case+'-missing')
            continue
        if not windows and case not in ['movies','state']: continue
        logcmd(v+'-'+case,[exe,'project_memory::profile_case','--ignored','--nocapture'],300,**extra)

def frames(v):
    from PIL import Image,ImageChops
    for case in ['small','keys','paint']:
        folder=tmp/(v+'-'+case+'-frames')
        folder.mkdir(exist_ok=True)
        if logcmd(v+'-render-'+case,[app,'render',cases/(case+'.aep'),'--comp','Main','--frames','0-2','-o',folder/'frame_####.png'],180):continue
        files=list(sorted(folder.glob('*.png')))
        with (results/(v+'-pixels-'+case+'.log')).open('w') as stream:
            print('frames',len(files),file=stream)
            if len(files)!=3:errors.append(v+'-frames-'+case)
            for path in files:
                pic=Image.open(path).convert('RGBA')
                raw=pic.tobytes()
                print(path.name,pic.size,pic.getextrema(),hashlib.sha256(raw).hexdigest(),file=stream)
                if v=='after':
                    orig=tmp/('before-'+case+'-frames')/path.name
                    prior=Image.open(orig).convert('RGBA')
                    diff=ImageChops.difference(prior,pic)
                    changed=sum(any(px) for px in diff.getdata())
                    print('different_pixels',changed,'max',diff.getextrema(),file=stream)
                    if changed:errors.append(v+'-pixel-'+case)

def checks(exe):
    if windows:
        logcmd('app-tests',[exe['bae_shell'],'shell::leaving::tests::','quitting_waits_for_the_auto_save','an_auto_save_publishes','a_local_auto_save_only_limits','--test-threads=1'])
        logcmd('instance',[exe['bae_platform'],'single_instance::tests::','--test-threads=1'])
    if windows:logcmd('motion',[exe['bae_ui_motion'],'thumbnail_comp_writes_only','--test-threads=1'])
    if windows:logcmd('stats',[exe['size'],'size_of_an_ae_project_discloses','--test-threads=1'])
    if not windows:
        sp.check_call(['git','restore','--source',sys.argv[4],'--','apps/bae/src/acceptance/project_memory.rs','crates/bae-media/src/memory.rs','crates/bae-ui-motion/src/playback.rs'])
        packages='-p bae-shell -p bae-host -p bae-interop-ae'.split()
        logcmd('lint',['cargo','clippy','--locked',*cpu,*packages,'--all-targets','--no-deps','--','-D','warnings'])

def run(name,fn,*args):
    try:fn(*args)
    except Exception:
        errors.append(name)
        traceback.print_exc()
        (results/(name+'-exception.log')).write_text(traceback.format_exc(),encoding='utf-8')

def branch(ref):
    sp.check_call(['git','switch','--detach',ref])
    print('disk',shutil.disk_usage('.').free>>20,flush=True)

if __name__=='__main__':
    if 'movies' in os.getenv('BAE_CASES','movies'):
        if windows:
            import imageio_ffmpeg
            ffmpeg=imageio_ffmpeg.get_ffmpeg_exe()
        else:ffmpeg='ffmpeg'
        sp.check_call([ffmpeg,'-loglevel','error','-f','lavfi','-i','color=c=orange:s=320x180:r=25','-t','600','-c:v','qtrle','-g','25','-pix_fmt','argb',cases/'sample.mov'])
    for v,ref in zip(['before','after'],sys.argv[1:3]):
        branch(ref)
        exe=rust_test(v)
        if exe:
            run(v+'-profile',profile,v,exe['bae_shell'])
            if windows:run(v+'-frames',frames,v)
            if not windows:
                if v=='after':run('targeted',checks,exe)
                continue
            binary=exe.get('bae',app)
            if not Path(binary).exists():errors.append(v+'-desktop')
            else:
                for case in ['small','opaque']:
                    logcmd(v+'-'+case+'-native',[sys.executable,'-u',tmp/'native.py',binary,cases/(case+'.aep'),results/(v+'-'+case),v],210)
                if v=='after':logcmd('inventory',[binary,'size',cases/'opaque.aep'])
            if v=='after':run('targeted',checks,exe)
    print('failures',errors)
    (results/'status.log').write_text(repr(errors))
    sys.exit(bool(errors))
