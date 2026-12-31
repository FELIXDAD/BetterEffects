#!/bin/bash
# train.sh <part>: what one machine of a train does (train.yml calls it, in the folder of the code). Everything is tried, also after something failed.
set +e; part=$1; here=$(cd "$(dirname "$0")" && pwd); O=$RUNNER_TEMP/o; mkdir -p "$O"; r=$O/result.txt; for f in tests clippy; do tr -d '\r' < "$here/$f.txt" > "$here/$f"; done; # (Git on Windows writes them with other line ends.)
 py=$(command -v python3 || command -v python); export PYTHONIOENCODING=utf-8
say() { echo "$*" | tee -a "$r"; }
say "$part: of $(git rev-parse HEAD) ($(git log -1 --format=%s | cut -c1-80)), $(date -u +%H:%M) UTC"
tests() {
  n=0; while IFS='|' read -u 3 -r parts what; do case "$parts" in '#'*|'') continue;; esac; case " $parts " in *" $1 "*) ;; *) continue;; esac
    n=$((n+1)); s=$SECONDS; verb="test --no-fail-fast"; case "$what" in *" build "*) verb=build; what=${what/ build / };; esac # (what a test starts, but does not compile)
    # (On Linux the graphics are not compiled in unless they are asked for.)
    [ "$part" = linux ] && [[ "$what" =~ bae-(media|plugin|aex|render|effects|ui-|text) ]] && [[ "$what" != *bae-ui-market* ]] && [[ "$what" != *bae-aex-host* ]] && [[ "$what" != *--features* ]] && { t=" $what "; what="${t%% -- *} --features bae-gpu/vulkan"; [[ "$t" = *" -- "* ]] && what="$what -- ${t#* -- }"; }
     # ("# limit 900" in the list: a group that takes longer is ended, and says what was running.)
     lim=$(sed -n 's/^# limit \([0-9]*\).*/\1/p' "$here/tests" | head -1); if ! command -v timeout > /dev/null; then
       if command -v gtimeout > /dev/null; then timeout() { gtimeout "$@"; }
       else
         timeout() {
           "$py" -c '
import os, signal, subprocess, sys
p = subprocess.Popen(sys.argv[4:], start_new_session=True)
try:
    sys.exit(p.wait(timeout=int(sys.argv[3])))
except subprocess.TimeoutExpired:
    os.killpg(p.pid, signal.SIGKILL)
    p.wait()
    sys.exit(124)
' "$@"
         }
       fi
     fi
if [[ "$what" == *"a_crash_blocks_only_the_responsible_file_until_reload"* ]]; then
  export BAE_AEX_TEST_CRASH_ON_FRAME=1
else
  unset BAE_AEX_TEST_CRASH_ON_FRAME
fi
     ${lim:+timeout -k 10 $lim} cargo $verb --color never --locked $what > "$O/test-$n.log" 2>&1 < /dev/null; c=$?; [ $c != 124 ] || say "ENDED after $lim s"; grep -a 'has been running for over' "$O/test-$n.log" | tee -a "$r"
    say "$([ $c = 0 ] && echo ok || echo "RED $c") $((SECONDS-s))s $what: $(grep -aE '^test result' "$O/test-$n.log" | awk '{p+=$4; f+=$6; i+=$8} END{print p+0" passed, "f+0" failed, "i+0" ignored"}')"
    [ $c = 0 ] && [ "$verb" != build ] && ! grep -aqE '^test result: ok\. [1-9]' "$O/test-$n.log" && say "RED nothing was tested: no test is called that ($what)"
    [ $c = 0 ] || { grep -aE '^test .*FAILED|^error|panicked at' -A3 "$O/test-$n.log" | grep -av '^--' | cut -c1-300 | head -60 | tee -a "$r"; }
  done 3< "$here/tests"
}
clip() { s=$SECONDS; c0=$(cat "$here/clippy"); [ -n "${c0//[[:space:]]/}" ] || { say "no clippy asked for"; return 0; }; [ "$part" = linux ] && c0=${c0/-p bae-aex-runner/} && c0=${c0/-p bae-shell/} && c0=${c0/-p bae /} # (none of them compiles there yet)
   [ -n "${c0//[[:space:]]/}" ] || { say "no clippy asked for"; return 0; }
   cargo clippy --color never --locked --no-deps $c0 --all-targets -- -D warnings > "$O/clippy.log" 2>&1; c=$?; say "$([ $c = 0 ] && echo ok || echo "RED $c") $((SECONDS-s))s clippy"; [ $c = 0 ] || grep -aE '^(error|warning)' -A9 "$O/clippy.log" | head -80 | tee -a "$r"; }
case $part in
  linux) cargo fmt --all --check > "$O/fmt.log" 2>&1 && say "ok fmt" || { say "RED fmt"; head -40 "$O/fmt.log" | tee -a "$r"; }
    for t in ci git merge-train progress-web; do (cd tools/$t && python3 -m unittest discover > "$O/py-$t.log" 2>&1) && say "ok tools/$t: $(grep -a '^Ran' "$O/py-$t.log")" || { say "RED tools/$t"; tail -30 "$O/py-$t.log" | tee -a "$r"; }; done
node --test crates/bae-cep/tests/node.test.cjs > "$O/node-cep.log" 2>&1 && say "ok CEP bridge" || { say "RED CEP bridge"; tail -40 "$O/node-cep.log" | tee -a "$r"; }
    clip; tests l
    if grep -q -e '^RED .*command_schemas' -e 'the_text_says_what_the_types_say.*FAILED' "$r" && [ ! -s "$O/command-schemas.log" ]; then
      cargo xtask schemas > "$O/schemas.log" 2>&1 && cp crates/bae-model/command-schemas.txt "$O/command-schemas.log"
    fi;;
  win-a) tests a;;
  win-b) clip; cargo build --locked -p bae-aex-runner > "$O/runner.log" 2>&1 || say "RED build bae-aex-runner";
    export BAE_AEX_RUNNER="$(cygpath -aw target/debug/bae-aex-runner.exe)"
    export BAE_AEX_TEST_READER="$(cygpath -aw "$RUNNER_TEMP/aeio/aeio_reader.aex")"
    export BAE_AEX_TEST_PULSE="$(cygpath -aw "$RUNNER_TEMP/pulse/aeio_reader.aex")"
    export BAE_AEX_TEST_UNLABELED="$(cygpath -aw "$RUNNER_TEMP/nolabel/aeio_reader.aex")"
    mkdir -p "$RUNNER_TEMP/aeio" "$RUNNER_TEMP/pulse" "$RUNNER_TEMP/nolabel"
    cp "$here/aeio_train.rs" crates/bae-aex-runner/tests/aeio_train.rs
    tests b;;
  mac) clip; tests m;;
  mac-b) tests n;;
  mac-intel) tests m;;
esac
say "$part: done, $((SECONDS/60)) minutes, $(date -u +%H:%M) UTC"; ! grep -q '^RED' "$r"
