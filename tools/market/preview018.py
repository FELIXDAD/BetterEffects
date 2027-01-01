"""Verify the shared icon fixture and the review-only screenshot path on Windows."""
import hashlib
import json
from pathlib import Path
import shutil
import tempfile
import check
import skin_previews
bae=Path('target/release/bae.exe').resolve()
out=Path('preview-artifact')
sample=Path('sample/assets/skins')
with tempfile.TemporaryDirectory() as t:
    data=Path(t)
    home=data/'home'
    package=data/'studio'
    (package/'skins').mkdir(parents=True)
    (package/'bae-plugin.toml').write_text("""schema_version = 1
[plugin]
id = "org.bae.preview-studio"
version = "1.0.0"
api = "1.1"
host = ">=0.2.16"
name = "Studio"
authors = ["BAE"]
license = "Apache-2.0"
[[skin]]
id = "studio"
name = "Studio"
file = "skins/studio.toml"
""")
    shutil.copyfile(sample/'bae.toml',package/'skins/studio.toml')
    shutil.copytree(sample/'icons',package/'skins/icons')
    icons=sorted((package/'skins/icons').glob('*.svg'))
    assert len(icons)==40
    icon=icons[0]
    saved=icon.read_bytes()
    icon.write_bytes(b'<svg viewBox="0 0 16 16"><script /></svg>')
    code,rejected=check.run(bae,home,'info',str(package))
    assert code!=0,rejected
    print('PASS invalid icon rejected')
    icon.write_bytes(saved)
    code,info=check.run(bae,home,'info',str(package))
    assert code==0,info
    assert info['level']=='content' and not info.get("asks"),info
    code,res=check.run(bae,home,'install',str(package))
    assert code==0,res
    print('PASS installed 40 icons')
    with tempfile.TemporaryDirectory() as work:
        try:
            skin_previews.generate(bae,home,dict(kind='skin',cover='untested.jpg'),info,out)
        except Exception as e:
            print(getattr(e,'stderr',b'')[-1600:])
            raise
    record=json.loads((out/(info['fingerprint']+'.json')).read_text())
    assert len(record['images'])==1 and record['id']==info['id']
    photo=record['images'][0]
    data=(out/Path(photo['url']).name).read_bytes()
    assert len(data)==photo['size'] and hashlib.sha256(data).hexdigest()==photo['sha256']
    print('PASS trusted screenshot',len(data),record['fingerprint'])
    code,gone=check.run(bae,home,'remove',info['id'])
    assert code==0,gone
    assert not (home/'plugins'/info['id']/info['version']).exists()
    print('PASS cleaned private skin files')
