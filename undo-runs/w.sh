# Windows, the rest: the dialog
. undo-runs/head.sh
t -p bae-shell --lib -- an_agents_sublayer_is_anothers_only what_is_seen_is_what_goes_out
r cargo build -q --message-format short -p bae --bin bae
pip install -q pillow comtypes 2>&1 | tail -1; [ -x target/debug/bae.exe ] && { r python undo-runs/win_box.py target/debug/bae.exe $(cygpath -m $HOME)/box; python - "$(cygpath -m $HOME)/box" <<'P'
import base64,glob,io,sys
from PIL import Image
# (The restored job hands no files over: the pictures go into the log, small.)
for f in sorted(glob.glob(sys.argv[1]+"/*.png")):
    if any(w in f for w in ("dialog","aep","checked","said","stopped")):
        p=Image.open(f).convert("RGB"); p.thumbnail((1100,1100)); b=io.BytesIO(); p.save(b,"JPEG",quality=55); print("PICTURE",f.replace("\\","/").rsplit("/",1)[1],base64.b64encode(b.getvalue()).decode())
P
}
