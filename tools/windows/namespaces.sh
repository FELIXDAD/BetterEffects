#!/bin/bash
set -euo pipefail
umask 077
test "$GITHUB_ACTIONS" = true
test "$RUNNER_ENVIRONMENT" = github-hosted
test "$(id -u)" -ne 0
left="bae-$GITHUB_RUN_ID-L"
right="bae-$GITHUB_RUN_ID-R"
scratch=$(mktemp -d "$RUNNER_TEMP/peers.XXXXXXXX")
names=()
cleanup() {
  for n in "${names[@]}"; do sudo ip netns del "$n"; done
}
trap cleanup EXIT
for n in "$left" "$right"; do
  sudo ip netns add "$n"
  names+=("$n")
  sudo ip -n "$n" link set lo up
done
sudo ip -n "$left" link add owner0 type veth peer name peer0 netns "$right"
sudo ip -n "$left" address add 10.87.19.1/30 dev owner0
sudo ip -n "$right" address add 10.87.19.2/30 dev peer0
sudo ip -n "$left" link set owner0 up
sudo ip -n "$right" link set peer0 up
for n in "$left" "$right"; do
  test -z "$(sudo ip -n "$n" route show default)"
done
run_in() {
  local where=$1
  shift
  sudo ip netns exec "$where" sudo -u "$(id -un)" env -i PATH=/usr/bin:/bin \
    LANG=C.UTF-8 GITHUB_ACTIONS=true RUNNER_ENVIRONMENT=github-hosted \
    RUN_DIR="$scratch" HOME="$scratch" BAE_GPU_VALIDATION=0 \
    timeout -k 8 300 "$@"
}
test -x "$1"
test -x "$2"
out=0
run_in "$left" "$1" --exact separate_hub >"$scratch/hub.log" 2>&1 &
owner=$!
run_in "$right" "$1" --exact separate_client >"$scratch/client.log" 2>&1 || out=1
wait "$owner" || out=1
if [ "$out" = 0 ] && grep -q 'test separate_hub ... ok' "$scratch/hub.log" &&
    grep -q 'test separate_client ... ok' "$scratch/client.log"; then
  echo 'PASS Hub across private IPs, member removal, surviving session, invitation invalidation and restart'
else
  echo 'FAIL Hub protocol'
  out=1
fi
desktop() {
  run_in "$1" xvfb-run -n "$2" -s '-screen 0 1920x1080x24 -nolisten tcp' \
    dbus-run-session -- python3 -I -B -u "$PWD/tools/windows/folder.py" "$3" "$4" "$scratch"
}
desktop "$left" 61 owner "$2" >"$scratch/owner.log" 2>&1 &
owner=$!
desktop "$right" 62 peer "$2" >"$scratch/peer.log" 2>&1 || out=1
wait "$owner" || out=1
for side in peer owner; do
  if grep -q "^PASS $side saw all four compositions in the original window$" "$scratch/$side.log"; then
    echo "PASS Linux $side observed four compositions in one session"
  else
    echo "FAIL Linux $side"
    grep -E '^FAIL [[:alnum:]]+ \[' "$scratch/$side.log" || true
    out=1
  fi
done
exit "$out"
