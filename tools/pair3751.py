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
    with (tmp/'build.json').open('wb') as out, (results/(v+'-build.log')).open('wb') as err:
        code=sp.run(['cargo','test','--locked','-p','bae-shell',*cpu,'--lib','--no-run','--message-format=json'],stdout=out,stderr=err).returncode
    exe=None
    with (results/(v+'-errors.log')).open('w',encoding='utf-8') as err:
        for record in (tmp/'build.json').read_text(encoding='utf-8',errors='replace').splitlines():
            obj=json.loads(record)
            if obj.get('executable') and obj['target']['name']=='bae_shell':
                exe=obj['executable']
            if obj.get('message',{}).get('level')=='error':
                err.write(obj['message']['rendered']+'\n')
    if code or not exe:
        print((results/(v+'-errors.log')).read_text(encoding='utf-8')[:3000])
        errors.append(v+'-build')
        return
    return exe

def profile(v,exe):
    for case in os.getenv('BAE_CASES','small sim16 sim32 keys layers paint large movies opaque state').split():
        path=cases/('small.aep' if case.startswith('sim') else case+'.aep')
        extra={'BAE_MEMORY_PROJECT':str(path)}
        if not path.is_file() and logcmd('generate-'+case,[exe,'project_memory::generate_case','--ignored','--nocapture'],300,**extra): continue
        if case.startswith('sim'):
            extra['BAE_MEMORY_SIM']=case[3:]
        if not path.is_file():
            errors.append(case+'-missing')
            continue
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
    logcmd('app-tests',[exe,'shell::leaving::tests::','projects_are_added_by_their_time','the_most_recent_project_opens','quitting_waits_for_the_auto_save','an_auto_save_publishes','a_local_auto_save_only_limits','at_every_step_of_a_rotation','the_plugins_a_project_uses_are_read_first','effects_of_referenced_projects_are_used','an_ae_project_opens_with_the_comps_that_were_open','a_due_auto_save_does_not_start','--test-threads=1'])
    testcases={
        'instance':'-p bae-platform --lib -- single_instance::tests::',
        'model':'-p bae-model --test references -- shared_readers_expire a_reading_copy_is',
        'media':'-p bae-media --lib -- system_ram_limits_follow filling_the_cache_to_a_three_gib',
        'motion':'-p bae-ui-motion --lib -- thumbnail_comp_writes_only a_composition_preview_uses_its_poster one_frame_applies_to_the_queue the_ram_budget_holds_through_swings',
        'host':'-p bae-host --lib -- the_open_comps_of_an_ae_project_are_read_and_written footage_found_beside_the_project_is_known_in_another_folder',
        'interop':'-p bae-interop-ae --lib -- packet::tests:: path_names::tests::',
        'stats':'-p bae --test size --',
        'steps':'-p bae-render --lib -- a_card_with_its_own_memory_draws_more_in_one_go final_output_keeps_large_textures',
        'frames':'-p bae-effects --test frame_parts -- masks_have_the_same_bits_in_parts parts_only_where_they_save_memory',
    }
    for k,arg in testcases.items():
        if windows and k not in ['instance','model','media']:continue
        flags=cpu if k in ['motion','media','stats','steps','frames'] else []
        logcmd(k,['cargo','test','--locked',*flags,*arg.split(),'--test-threads=1'])
    if not windows:
        packages='-p bae -p bae-shell -p bae-effects -p bae-host -p bae-interop-ae -p bae-media -p bae-render -p bae-ui-motion -p bae-model -p bae-platform'.split()
        logcmd('lint',['cargo','clippy','--locked',*cpu,*packages,'--all-targets','--','-D','warnings'])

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
        sp.check_call([ffmpeg,'-loglevel','error','-f','lavfi','-i','color=c=orange:s=320x180:r=25','-t','600','-c:v','libx264','-preset','ultrafast','-crf','28','-pix_fmt','yuv420p',cases/'sample.mov'])
    for v,ref in zip(['before','after'],sys.argv[1:3]):
        branch(ref)
        exe=rust_test(v)
        if exe:
            run(v+'-profile',profile,v,exe)
        if not logcmd(v+'-desktop',['cargo','build','--locked','-p','bae','-p','bae-shell',*cpu]):
            run(v+'-frames',frames,v)
            logcmd(v+'-native',[sys.executable,'-u',tmp/'native.py',app,cases/'small.aep',results/v,v],420)
        if v=='after' and exe:run('targeted',checks,exe)
    if windows:
        for v,ref in zip(['before','after'],sys.argv[3:5]):
            branch(ref)
            file=results/(v+'-size.json')
            rc=logcmd(v+'-size',['cargo','xtask','size','--no-breakdown','--json',file],7200,False)
            if not file.exists():errors.append(v+'-size')
            if v=='after' and not rc:logcmd('inventory',[root/'target/release/bae.exe','size',cases/'small.aep'])
    print('failures',errors)
    (results/'status.log').write_text(repr(errors))
    sys.exit(bool(errors))
