#!/usr/bin/env bash
# Installs an APK on the running emulator or phone and tries it: it starts, a menu opens, a new
# composition is made and saved, and all is still there after a while in the background.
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

# How many pixels of two pictures differ, 0 if they cannot be compared.
differ() {
  local n
  n="$(compare -metric AE -fuzz 2% "$out/$1.png" "$out/$2.png" null: 2>&1 | grep -o '^[0-9]*' || true)"
  echo "${n:-0}"
}
# Taps what the system shows with this text or name (Android's own dialogs, not BAE's window).
tap() {
  local at
  for _ in $(seq 10); do
    adb exec-out uiautomator dump /dev/tty > "$out/dialog.xml" 2>/dev/null || true
    at="$(grep -o "<node[^>]*$1[^>]*>" "$out/dialog.xml" | head -1 |
      sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p')"
    if [[ -n "$at" ]]; then
      read -r left top right bottom <<< "$at"
      adb shell input tap $(((left + right) / 2)) $(((top + bottom) / 2))
      return
    fi
    sleep 2
  done
  fail "nothing with $1 to tap"
}
keys() { adb shell input keycombination -t 200 "$@"; }

adb logcat -c || true
adb install -r "$apk"
# What the user is asked for when they open or save a file.
adb shell appops set --uid "$app" MANAGE_EXTERNAL_STORAGE allow
# In Chinese (Android 13 can have a language for one app).
adb shell cmd locale set-app-locales "$app" --locales zh-CN || true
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
changed="$(differ 1-start 2-menu)"
[[ "$changed" -gt 5000 ]] || fail "no menu came ($changed pixels)"
adb shell input keyevent KEYCODE_ESCAPE

echo "== a new composition, saved"
keys KEYCODE_CTRL_LEFT KEYCODE_N
shot 3-new
changed="$(differ 1-start 3-new)"
[[ "$changed" -gt 20000 ]] || fail "Ctrl+N did nothing ($changed pixels)"
adb shell input keyevent KEYCODE_ENTER
shot 4-composition 4
adb shell touch /data/local/tmp/bae-began
keys KEYCODE_CTRL_LEFT KEYCODE_S
sleep 3
shot 5-save 1
tap 'resource-id="android:id/button1"'
sleep 4
saved="$(adb shell find /sdcard -maxdepth 1 -name "'*.bae'" -newer /data/local/tmp/bae-began)"
[[ -n "$saved" ]] || fail "no project was saved"
adb shell ls -l "'$saved'"
shot 6-saved 1

echo "== it comes back from the background"
adb shell input keyevent KEYCODE_HOME
shot 7-home
adb shell am start -W -n "$app/.BaeActivity"
shot 8-back 5
lives || fail "BAE ended in the background"
changed="$(differ 6-saved 8-back)"
[[ "$changed" -lt $((width * height / 50)) ]] || fail "not the same after the background ($changed pixels)"

echo "== and after Android ended it there, with a change that is not saved"
keys KEYCODE_CTRL_LEFT KEYCODE_N
sleep 3
adb shell input keyevent KEYCODE_ENTER
shot 9-second 4
adb shell input keyevent KEYCODE_HOME
sleep 4
adb shell am kill "$app"
sleep 2
! lives || fail "it is still there"
adb shell am start -W -n "$app/.BaeActivity"
sleep 10
lives || fail "BAE did not start again"
shot 10-again 5
adb logcat -d > "$out/logcat.txt"
! grep -E "FATAL|F DEBUG" "$out/logcat.txt"
echo "== the APK works"
