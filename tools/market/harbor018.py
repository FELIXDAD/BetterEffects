from pathlib import Path
import tempfile
import shutil
import check
import skin_previews
bae=Path('target/release/bae.exe').resolve()
with tempfile.TemporaryDirectory() as t:
    home=Path(t)/'night'
    source=Path(t)/'package'
    shutil.copytree('plugins/market/night-harbor',source)
    f=source/'bae-plugin.toml'
    f.write_text(f.read_text(encoding='utf-8').replace('>=0.2.18','>=0.2.16'),encoding='utf-8')
    code,info=check.run(bae,home,'info',str(source))
    assert code==0,info
    code,res=check.run(bae,home,'install',str(source))
    assert code==0,res
    try:
        skin_previews.generate(bae,home,dict(kind='skin',cover='untested.jpg'),info,Path('preview-artifact/harbor'))
    except Exception as e:
        print(getattr(e,'stderr',b'')[-1600:])
        raise
    assert check.run(bae,home,'remove',info['id'])[0]==0
    print('PASS classic night harbor',info['fingerprint'])
