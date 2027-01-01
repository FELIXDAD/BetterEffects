from pathlib import Path
import tempfile,subprocess,os,json
host=Path('target/debug/bae').resolve()
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    def plugin(*args):
        env={'HOME':tmp,'BAE_HOME':tmp,'PATH':os.environ['PATH'],'BAE_LANG':'en','TMPDIR':tmp}
        if args[0]=='check':
            subprocess.run([host,'plugin',*args],env=env,check=True,timeout=60)
            return {}
        result=subprocess.run([host,'plugin',*args,'--json'],env=env,capture_output=True,text=True,timeout=60)
        if result.returncode:
            raise RuntimeError(f'{args[0]} {result.returncode} {result.stdout[-300:]} {result.stderr[-300:]}')
        return json.loads(result.stdout[result.stdout.index('{'):])
    for name in ['number-layers','plain-title','soft-start','soft-tint']:
        src=Path('docs/plugins/samples')/name
        dst=root/name
        dst.mkdir()
        plugin('check',src)
        plugin('pack',src,'--out',dst)
        package,=dst.glob('*.baeplugin')
        info=plugin('info',package)
        approval=['--approve',info['approval']] if 'approval' in info else []
        plugin('install',package,*approval)
        assert plugin('info',info['id'])['version']==info['version']
        plugin('remove',info['id'])
        print('checked, packed, installed and removed',name,info['version'])
