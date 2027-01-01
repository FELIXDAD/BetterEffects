#!/usr/bin/env bash
set -euo pipefail
export BAE_REQUIRE_GPU=1 BAE_GPU_VALIDATION=0
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_RELEASE_STRIP=none
export BAE_SEQUENCE_FPS=30 BAE_SEQUENCE_HZ=60 BAE_SEQUENCE_MODE=play
kit="$RUNNER_TEMP/perf019"
out="$RUNNER_TEMP/results"
mkdir -p "$out"
if [[ $RUNNER_OS = Windows ]]; then
  export WGPU_BACKEND=dx12 WGPU_DX12_COMPILER=fxc BAE_GPU_BACKEND=dx12
  export BAE_SEQUENCE="$(cygpath -am "$PWD/h264-2160.mp4")"
  py=python
else
  export BAE_SEQUENCE="$PWD/h264-2160.mp4"
  py=python3
fi
if [[ $RUNNER_OS = Windows ]]; then "$py" "$kit/generate.py" generate; fi
status=0
run() {
  local name=$1
  shift
  echo "## $name $LABEL"
  "$@" 2>&1 | tee "$out/$LABEL-$name.txt" || status=1
}
for LABEL in base after; do
  export LABEL BAE_CHECK_BUILD="$LABEL" BAE_HOME="$RUNNER_TEMP/home-$LABEL"
  rev=$(awk -v k=$LABEL '$1==k{print $2}' "$kit/pair.tsv")
  git switch --quiet --detach "$rev"
  "$py" "$kit/fixtures.py"
  args=(cargo test --locked --release)
  opts=(--test-threads=1 --nocapture)
  for PAIR in offset one; do
    export PAIR
    run "sequence-$PAIR" "${args[@]}" -p bae-ui-motion --lib -- tests::playback_sequence::playback_sequence --exact --ignored "${opts[@]}"
  done
  git restore -- crates
  rm -f crates/bae-effects/tests/perf019.rs crates/bae-aex-runner/tests/{slot,stack}_perf.rs crates/bae-ui-motion/src/tests/panel3653.rs
  df -h .
done
"$py" - "$kit/pair.tsv" "$out" "$status" <<'ENDPY'
from pathlib import Path
import re,sys
report,out=map(Path,sys.argv[1:3])
def test(label,case):
    s=(out/(label+"-sequence-"+case+".txt")).read_text(errors="replace")
    t=re.search("TO_TEN "+case+" ([0-9.]+)",s)
    passed=("test result: ok. 1 passed" in s and s.count("COMPARE sequence-"+case)==10 and "shown=10 " in s and "dropped=0 " in s)
    print(label,case,t and t[1],passed)
    return float(t[1]) if t and passed else None
window=[test(label,case) for label in ('base','after') for case in ('one','offset')]
b1,b2,a1,a2=window
use=sys.argv[3]=="0" and all(window) and a2<b2 and a1<=b1*1.01
pair=dict(l.split() for l in report.read_text().splitlines())
print("Keep staggered playback:",use)
if not use:pair["after"]=pair["slim"]
s="".join(k+" "+pair[k]+chr(10) for k in ("base","after"))
report.write_text(s)
(out/'tested.tsv').write_text(s)
ENDPY
