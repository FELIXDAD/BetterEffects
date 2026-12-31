set -euo pipefail
export BAE_GPU_BACKEND=vulkan BAE_REQUIRE_GPU=1 XDG_RUNTIME_DIR="$RUNNER_TEMP"
{
 uname -a; nproc; free -m; cat /sys/fs/cgroup/memory.max || true; df -h .; du -sh target
} | tee results/machine.txt
one() {
    local file="$RUNNER_TEMP/fixture-$1"
    mkdir -p "$file"
    export MIB="$1" FIXTURE="$file/mask.$2" BAE_HOME="$file/home"
    mkdir -p "$BAE_HOME"
    local status=0
    for CASE in generate measure; do
      export CASE
      timeout 1800 /usr/bin/time -v target/release/bae 2>&1 |tee "results/$1-$CASE.txt" || { status=1;break; }
    done
    if [[ -f "$FIXTURE" && "$2" = bae ]];then
      python3 - "$FIXTURE" <<'PY2' |tee "results/$1-zip.txt"
import sys,zipfile,os,time
p=sys.argv[1]
with zipfile.ZipFile(p) as z:
 for e in z.infolist():print(e.filename,e.file_size,e.compress_size,e.compress_type)
a=time.perf_counter()
with open(p,'rb') as f,open(p+'.copy','xb') as g:
 while block:=f.read(4<<20):g.write(block)
 g.flush();os.fsync(g.fileno())
print('warm read plus copy fsync ms',(time.perf_counter()-a)*1000)
PY2
    fi
    if [[ -e "$file/whole.bae" ]]; then
      unzip -t "$file/whole.bae" |tee -a results/unzip.txt
      if [ "$1" = 335 ]; then
        cp "$file/whole.bae" "$RUNNER_TEMP/read.bae"
      fi
    fi
    du -ah "$file"|tail -20
    rm -rf "$file"
    return "$status"
}
CASE=tiny FIXTURE="$RUNNER_TEMP/tiny.bae" target/release/bae |tee results/tiny.txt
bash checks/share.sh 2>&1 |tee results/smb.txt || echo 'No SMB mount'
unset LONG
one 2 bae
export LONG=1
rc=0

one 335 bae || rc=1
one 1331 bae || rc=1
python3 - <<'PY' |tee results/limits.txt
import re,pathlib
s=pathlib.Path("results/1331-measure.txt").read_text()
for which,metric,maxval in [("open",r"PROBE open .*?hwm=(\d+)",5000*1024),("save",r"PART pack .*?put_ms=([.\d]+)",20000)]:
 v=float(re.findall(metric,s)[0])
 print(which, v, "limit",maxval,"PASS" if v<maxval else "FAIL",flush=True)
PY
bash checks/legacy.sh 2>&1|tee results/legacy.txt
exit "$rc"
