"""Disposable two-platform market rehearsal. Run in the source checkout, with a new private output folder."""
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import socketserver
class LocalCatalog(ThreadingHTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name,self.server_port=self.server_address
        assert self.server_name=="127.0.0.1"

import sys, os, shutil, json, hashlib, subprocess, re, time

command, dest, *args = sys.argv[1:]
work = Path(dest).resolve()
home, market, key = work/'home', work/'market', work/'test-key'
server = 'http://127.0.0.1:8137/catalog.signed'
panel='com.example.panel-align'
pen='org.bae.bspline'
def write(file, value):
    file.parent.mkdir(parents=True,exist_ok=True)
    file.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
def env():
    keep={'PATH','PATHEXT','TEMP','TMP','TMPDIR','SYSTEMROOT','WINDIR','COMSPEC','SYSTEMDRIVE','USERPROFILE'}
    return dict({k:v for k,v in os.environ.items() if k.upper() in keep},
                HOME=str(work/'author'),BAE_HOME=str(work/'author'),BAE_LANG='en')
def run(*a, plus=None):
    cmd=list(map(str,a))
    cp=subprocess.run(cmd,capture_output=True,encoding='utf-8',errors='replace',timeout=120,env=dict(env(),**(plus or {})))
    if cp.returncode:
        raise RuntimeError(f'{cmd[1:]} failed {cp.returncode}: {cp.stdout[-900:]} {cp.stderr[-600:]}')
    return cp.stdout.strip()
def switch(value):
    if value not in {'1','2','3','4','offline','damaged'}:raise ValueError(value)
    temp=work/'switch.new'
    temp.write_text(value,encoding='utf-8')
    os.replace(temp,work/'live')
    print('serving',value,round(time.time()*1000))
def release(bae,name,version):
    ident=panel if name=='panel-align' else pen
    d=work/'author'/f'{name}-{version}'
    shutil.copytree(Path('plugins/examples')/name,d)
    f=d/'bae-plugin.toml'
    text=f.read_text('utf-8').replace('version = "1.0.0"',f'version = "{version}"')
    if ident==panel:
        text=text.replace('[permissions]',f'''authors = ["Example"]
[market]
kind = "panel"
category = "animation"
repository = "https://github.com/FELIXDAD/BetterEffects/tree/dev/plugins/examples/panel-align"
about = "Select layers to align positions."
changes = "Test release {version}."
[permissions]''')
        if version=='1.2.0':
            text=text.replace('[permissions]','[permissions]\nstorage = true')
        with (d/'align.js').open('a',encoding='utf-8') as code:code.write(f'\n// Rehearsal {version}\n')
    text=text.replace('[market]','[market]\ncover = "cover.jpg"')
    f.write_text(text,'utf-8')
    shutil.copyfile('plugins/market/halftone/images/cover.jpg',d/'cover.jpg')
    shutil.copyfile('LICENSE',d/'LICENSE')
    out=work/'packed'/f'{name}-{version}'
    out.mkdir(parents=True)
    def plugin(*a):
        text=run(bae,'plugin',*a,'--json')
        return json.loads(text[text.index('{'):])
    plugin('pack',d,'--out',out)
    pkg=next(out.glob('*.baeplugin'))
    info=plugin('info',pkg)
    assert info['id']==ident and info['version']==version
    entry=plugin('release-entry',pkg,'--market',market)['entry']
    assert entry['versions'][0]['version']==version and entry['versions'][0]['fingerprint']==info['fingerprint']
    write(market/'entries'/f'{ident}.json',entry)
    if ident==pen: assert info['level']=='script' and info.get('approval') and [g['key'] for g in info['asks']]==['project:write','storage']
    print(ident,version,[g['key'] for g in info.get('asks',[])])
def setup():
    bae=Path(args[0]).resolve(strict=True)
    xtask=Path((work/'xtask').read_text('utf-8'))
    public=(work/'test-public').read_text('utf-8')
    market.mkdir()
    shutil.copyfile('market/kinds.json',market/'kinds.json')
    folder=work/'ae'/'Scripts'
    folder.mkdir(parents=True)
    (folder/'Market Compass.jsx').write_text('var compass = "Rehearsal";\n','utf-8')
    write(home/'config/preferences.json',{"kind":"bae-preferences","version":1,"data":{"folders.added":str(folder.resolve()),"updates.check_automatically":False,"startup_repair.enable_home_screen":False,"previews.cache_frames_when_idle":False}})
    for i,version in enumerate(['1.0.0','1.1.0','1.2.0',None],1):
        if i==1: release(bae,'bspline','1.0.0')
        if version:release(bae,'panel-align',version)
        else:write(market/'withdrawn.json',{panel:{'versions':'*','why':{'en':'Withdrawn for this rehearsal.','zh-CN':'演练撤下。'}}})
        if version:
            before=['--before',work/f'previous-{i-1}'] if i>1 else []
            command=[sys.executable,'tools/market/check.py','--bae',bae,'--market',market,'--out',work/f'checked-{i}',*before]
            if i>1:command.append(market/'entries'/f'{panel}.json')
            sp=subprocess.run(command,capture_output=True,encoding='utf-8',errors='replace',timeout=120,env=env())
            print(sp.stdout,sp.stderr[-600:],flush=True)
            sp.check_returncode()
            shutil.copytree(market/'entries',work/f'previous-{i}'/'entries')
        run(xtask,'market','--dir',market,'--key',key,plus={'BAE_MARKET_KEY':public})
        shutil.copyfile(market/'catalog.signed',work/f'catalog-{i}')
    key.unlink()
    switch('1')
    print('Set BAE_HOME to',home)
class Service(BaseHTTPRequestHandler):
    def content(self,head=False):
        stage=(work/'live').read_text('utf-8')
        if stage=='offline':
            self.send_error(503);return
        path=self.path.partition('?')[0].lstrip('/')
        if path=='catalog.signed':
            file=work/('catalog-'+('2' if stage=='damaged' else stage))
        elif re.fullmatch(r'(?:packages|pictures)/[a-zA-Z0-9._-]+',path):
            file=market/path
        else:self.send_error(404);return
        if not file.is_file():self.send_error(404);return
        blob=file.read_bytes()
        if stage=='damaged' and path.endswith('.baeplugin'):blob=b'!' +blob[1:]
        etag='"'+hashlib.sha256(blob).hexdigest()+'"'
        same=self.headers.get('If-None-Match')==etag
        self.send_response(304 if same else 200)
        self.send_header('ETag',etag)
        self.send_header('Content-Length',str(0 if same else len(blob)))
        self.end_headers()
        if not head and not same:self.wfile.write(blob)
    def do_GET(self):self.content()
    def do_HEAD(self):self.content(True)
if command=='init':
    work.mkdir(parents=True,exist_ok=True)
    (work/'author').mkdir()
    xtask=Path(args[0]).resolve(strict=True)
    if os.name=="nt":
        import secrets
        with key.open("x", encoding="ascii") as f:f.write(secrets.token_hex(32))
    public=run(xtask,'update-key','--key',key)
    assert re.fullmatch('[a-f0-9]{64}',public)
    (work/'test-public').write_text(public,'utf-8')
    (work/'xtask').write_text(str(xtask),'utf-8')
    text=f'BAE_MARKET_KEY={public}\nBAE_MARKET_CATALOG={server}\n'
    if os.environ.get('GITHUB_ENV'):
        with open(os.environ['GITHUB_ENV'],'a',encoding='utf-8') as f:f.write(text)
    print(text)
elif command=='prepare':setup()
elif command=='serve':LocalCatalog(('127.0.0.1',8137),Service).serve_forever()
elif command=='switch':switch(args[0])
else:raise ValueError(command)
