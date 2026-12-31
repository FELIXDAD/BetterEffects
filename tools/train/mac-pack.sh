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
    [ "$part" = linux ] && [[ "$what" =~ bae-(media|plugin|aex|render|effects|ui|text) ]] && [[ "$what" != *bae-ui-market* ]] && [[ "$what" != *bae-aex-host* ]] && [[ "$what" != *--features* ]] && { t=" $what "; what="${t%% -- *} --features bae-gpu/vulkan"; [[ "$t" = *" -- "* ]] && what="$what -- ${t#* -- }"; }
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
     ${lim:+timeout -k 10 $lim} cargo $verb --color never --locked $what > "$O/test-$n.log" 2>&1 < /dev/null; c=$?; [ $c != 124 ] || say "ENDED after $lim s"; grep -a 'has been running for over' "$O/test-$n.log" | tee -a "$r"
    say "$([ $c = 0 ] && echo ok || echo "RED $c") $((SECONDS-s))s $what: $(grep -aE '^test result' "$O/test-$n.log" | awk '{p+=$4; f+=$6; i+=$8} END{print p+0" passed, "f+0" failed, "i+0" ignored"}')"
    [ $c = 0 ] && [ "$verb" != build ] && ! grep -aqE '^test result: ok\. [1-9]' "$O/test-$n.log" && say "RED nothing was tested: no test is called that ($what)"
    [ $c = 0 ] || { grep -aE '^test .*FAILED|^error|panicked at' -A3 "$O/test-$n.log" | grep -av '^--' | cut -c1-300 | head -60 | tee -a "$r"; }
  done 3< "$here/tests"
}
clip() { s=$SECONDS; c0=$(cat "$here/clippy"); [ -n "${c0//[[:space:]]/}" ] || { say "no clippy asked for"; return 0; }; [ "$part" = linux ] && c0=${c0/-p bae-aex-runner/} && c0=${c0/-p bae-shell/} && c0=${c0/-p bae /} # (none of them compiles there yet)
   [ -n "${c0//[[:space:]]/}" ] || { say "no clippy asked for"; return 0; }
   cargo clippy --color never --locked --no-deps $c0 --all-targets -- -D warnings > "$O/clippy.log" 2>&1; c=$?; say "$([ $c = 0 ] && echo ok || echo "RED $c") $((SECONDS-s))s clippy"; [ $c = 0 ] || grep -aE '^(error|warning)' -A9 "$O/clippy.log" | head -80 | tee -a "$r"; }
pack() { # as in ci.yml
  to_arm=(); [ "$part" = mac-package-intel ] && { rustup target add aarch64-apple-darwin; to_arm=(--target aarch64-apple-darwin); }
  s=$SECONDS; cargo xtask size ${to_arm[@]+"${to_arm[@]}"} --json size-report.json > "$O/size.log" 2>&1; c=$?; bin=$(jq -r .binary size-report.json); command -v cygpath > /dev/null && bin=$(cygpath -u "$bin")
  say "$([ $c = 0 ] && echo ok || echo "RED $c") $((SECONDS-s))s release build, bae is $(wc -c < "$bin" | tr -d ' ') bytes"; [ $c = 0 ] || tail -40 "$O/size.log" | tee -a "$r"
  if [ -f size-report.json ]; then
    jq -r '"measured " + (.bytes|tostring) + " bytes; budget " + (.budget_bytes|tostring) + " bytes"' size-report.json | tee -a "$r"
    grep -aFq "$BAE_BUILD_SHA" "$bin" || say "RED missing build id"
  else say "RED missing size report"; return 1; fi
  cargo xtask dist --official --no-build ${to_arm[@]+"${to_arm[@]}"} > "$O/dist.log" 2>&1 && say "ok package" || { say "RED package"; tail -30 "$O/dist.log" | tee -a "$r"; }
  grep -aE '^\| ' "$O/size.log" "$O/dist.log" | sed 's/^[^|]*//' | sort -u >> "$r"
(
  set -eo pipefail
  dir=$(dirname "$bin")
  mkdir -p target/symbols
  for name in bae bae-aex-runner; do
    uuid=$(dwarfdump --uuid "$dir/$name" | awk 'NR == 1 {print $2}')
    if [[ -n "$uuid" ]] && dwarfdump --uuid "$dir/$name.dSYM" 2>/dev/null | grep -Fq "$uuid"; then
      cp -RL "$dir/$name.dSYM" target/symbols/
    elif [[ "$name" == bae ]]; then
      echo "::error::Missing or mismatched bae.dSYM"
      exit 1
    else
      echo "::error::Missing or mismatched bae-aex-runner.dSYM"
      exit 1
    fi
  done
)
if [ "$?" -ne 0 ]; then say "RED missing Mac symbols or UUID mismatch"; fi
  to=$RUNNER_TEMP/libraries
  if [ "$RUNNER_OS" = macOS ]; then
    hdiutil attach -quiet -readonly -nobrowse -mountpoint "$to" target/dist/*.dmg || { say "RED cannot mount the DMG"; exit 1; }; p="$to/BAE.app/Contents/MacOS"
    say "DMG main executable $(wc -c < "$p/bae" | tr -d " ") bytes"
    for app in "$p"/*; do
      codesign --display --verbose=5 "$app" > "$O/$(basename "$app").codesign.log" 2>&1 || say "RED cannot read Mac signature"
      page=$(grep "^Page size=" "$O/$(basename "$app").codesign.log")
      say "$(basename "$app") $page"
      if grep -q -- "--pagesize" xtask/src/dist.rs && [ "$page" != "Page size=16384" ]; then say "RED unexpected Mac signature page"; fi
    done
    { "$py" tools/ci/system_libraries.py "$p"/* && "$py" tools/ci/oldest_macos.py "$to/BAE.app" && codesign --verify --deep --strict "$to/BAE.app"; } > "$O/checks.log" 2>&1; c=$?
    if [ "$part" = mac-package-intel ]; then echo "not started: it is for Apple silicon" > "$O/smoke.log"; k=0; else "$p/bae" --headless --smoke-test 30 > "$O/smoke.log" 2>&1; k=$?; fi; ls "$to/BAE.app/Contents" "$to/BAE.app/Contents/Resources" >> "$O/checks.log"
    hdiutil detach "$to" || { say "RED cannot unmount the DMG"; exit 1; }

  else
    "$py" -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' target/dist/*.zip "$to"
    say "ZIP main executable $(wc -c < "$to/bae.exe" | tr -d " ") bytes"
    cmp -s "$bin" "$to/bae.exe" || say "RED Windows package differs from the measured executable"
    "$py" tools/ci/system_libraries.py "$to"/*.exe > "$O/checks.log" 2>&1; c=$?; "$to/bae.exe" --headless --smoke-test 30 > "$O/smoke.log" 2>&1; k=$?; ls "$to" >> "$O/checks.log"
  fi
  say "$([ $c = 0 ] && echo ok || echo "RED $c") what the package needs"; [ $c = 0 ] || tail -20 "$O/checks.log" | tee -a "$r"
  say "$([ $k = 0 ] && echo ok || echo "RED $k") smoke: $(tail -1 "$O/smoke.log" | cut -c1-160)"
}
case $part in
  linux) cargo fmt --all --check > "$O/fmt.log" 2>&1 && say "ok fmt" || { say "RED fmt"; head -40 "$O/fmt.log" | tee -a "$r"; }
    for t in ci git merge-train progress-web; do (cd tools/$t && python3 -m unittest discover > "$O/py-$t.log" 2>&1) && say "ok tools/$t: $(grep -a '^Ran' "$O/py-$t.log")" || { say "RED tools/$t"; tail -30 "$O/py-$t.log" | tee -a "$r"; }; done
node --test crates/bae-cep/tests/node.test.cjs > "$O/node-cep.log" 2>&1 && say "ok CEP bridge" || { say "RED CEP bridge"; tail -40 "$O/node-cep.log" | tee -a "$r"; }
    clip; tests l
    if grep -q -e '^RED .*command_schemas' -e 'the_text_says_what_the_types_say.*FAILED' "$r" && [ ! -s "$O/command-schemas.log" ]; then
      cargo xtask schemas > "$O/schemas.log" 2>&1 && cp crates/bae-model/command-schemas.txt "$O/command-schemas.log"
    fi;;
  win-a) tests a;;
  win-b) clip; cargo build --locked -p bae-aex-runner > "$O/runner.log" 2>&1 || say "RED build bae-aex-runner"; tests b;;
  win-package) pack;;
  mac) clip; tests m;;
  mac-b) tests n;;
  mac-intel) tests m;;
  mac-package*) pack;;
esac
say "$part: done, $((SECONDS/60)) minutes, $(date -u +%H:%M) UTC"; ! grep -q '^RED' "$r"
