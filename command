cargo build -p bae 2>&1 | tail -3; pip install pillow comtypes --quiet; python -u tools/windows/card_gone.py target/debug/bae.exe "$(cygpath -w "$RUNNER_TEMP")/cg" 2>&1 | cut -c1-420; python - <<P
import glob,os
from PIL import Image
for f in glob.glob(os.path.join(os.environ["RUNNER_TEMP"],"cg","**","*.png"),recursive=True):
    im=Image.open(f).convert("RGB"); im.thumbnail((900,600)); im.save(os.path.join(os.environ["OUT"],os.path.relpath(f,os.path.join(os.environ["RUNNER_TEMP"],"cg")).replace(os.sep,"_").replace(" ","_")[:-4]+".jpg"),quality=60)
P
for l in "$RUNNER_TEMP"/cg/*/start*/bae.txt; do echo "-- $l"; grep -a "WARN\|ERROR\|lost" "$l" | cut -c1-240 | tail -12; done; true
