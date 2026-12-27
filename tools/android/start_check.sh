#!/usr/bin/env bash
# Installs an APK on the running emulator or phone, starts BAE and looks at it:
#   tools/android/start_check.sh BAE-0.2.8-x86_64-android.apk <folder for pictures and logs>
set -euo pipefail
apk="${1:?the APK}"
out="${2:?a folder}"
mkdir -p "$out"
app=io.github.felixdad.bae
shot() { sleep "${2:-3}"; adb exec-out screencap -p > "$out/$1.png"; }
lives() { [[ -n "$(adb shell pidof "$app" || true)" ]]; }
fail() {
  echo "$1"
  adb logcat -d > "$out/logcat.txt"
  grep -E "FATAL|F DEBUG|AndroidRuntime| BAE " "$out/logcat.txt" | tail -60
  exit 1
}

adb logcat -c || true
adb install -r "$apk"
# What the user is asked for when they open a file.
adb shell appops set --uid "$app" MANAGE_EXTERNAL_STORAGE allow
adb shell am start -W -n "$app/.BaeActivity"
for _ in $(seq 60); do
  lives || fail "BAE ended"
  adb logcat -d -s BAE | grep -q "warm-up done" && break
  sleep 2
done
shot 1-start 5
lives || fail "BAE ended"
colours="$(identify -format %k "$out/1-start.png" 2>/dev/null || echo 0)"
[[ "$colours" -gt 50 ]] || fail "an empty screen ($colours colours)"

echo "== a menu opens"
read -r width height < <(identify -format '%w %h\n' "$out/1-start.png")
adb shell input tap $((width / 64)) $((height / 80))
shot 2-menu
different="$(compare -metric AE "$out/1-start.png" "$out/2-menu.png" null: 2>&1 | grep -o '^[0-9]*' || true)"
[[ "${different:-0}" -gt 5000 ]] || fail "no menu came ($different pixels)"
adb shell input keyevent KEYCODE_ESCAPE

echo "== it comes back from the background"
adb shell input keyevent KEYCODE_HOME
shot 3-home
adb shell am start -W -n "$app/.BaeActivity"
shot 4-back 5
lives || fail "BAE ended in the background"
colours="$(identify -format %k "$out/4-back.png" 2>/dev/null || echo 0)"
[[ "$colours" -gt 50 ]] || fail "an empty screen after the background ($colours colours)"
adb logcat -d > "$out/logcat.txt"
! grep -E "FATAL|F DEBUG" "$out/logcat.txt"
echo "== the APK works"
