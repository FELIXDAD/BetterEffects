from pathlib import Path
import tempfile,subprocess
import skin_previews
bae=Path('target/debug/bae.exe').resolve()
with tempfile.TemporaryDirectory() as t:
    home=Path(t)/'home'
    home.mkdir()
    try: skin_previews.screenshot(bae,home,'market:org.bae.absent/missing',Path(t))
    except subprocess.CalledProcessError as e:
        print(e.stderr[-500:])
        assert b'market:org.bae.absent/missing' in e.stderr and not (Path(t)/'frame.bmp').exists()
    else: raise AssertionError('missing skin was replaced by the default')
    print('PASS missing skin rejected')
