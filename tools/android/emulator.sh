#!/usr/bin/env bash
# Starts an Android tablet on a machine without a screen and waits for it (GitHub's Ubuntu, or any
# Linux with KVM and the Android SDK).
set -euo pipefail
image="system-images;android-34;google_apis;x86_64"
bin="$ANDROID_HOME/cmdline-tools/latest/bin"
log="${1:-emulator.txt}"
# (The two programs look in different places by themselves.)
export ANDROID_AVD_HOME="${ANDROID_AVD_HOME:-$HOME/.android/avd}"
mkdir -p "$ANDROID_AVD_HOME"
yes | "$bin/sdkmanager" --install "$image" emulator platform-tools >/dev/null 2>&1 || true
echo no | "$bin/avdmanager" create avd --force -n bae -k "$image" -d pixel_tablet >/dev/null
nohup "$ANDROID_HOME/emulator/emulator" -avd bae -no-window -no-audio -no-boot-anim -no-snapshot \
  -gpu swiftshader_indirect -memory 4096 -cores 4 > "$log" 2>&1 &
emulator=$!
export PATH="$ANDROID_HOME/platform-tools:$PATH"
for _ in $(seq 200); do
  [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
  kill -0 "$emulator" 2>/dev/null || { tail -20 "$log"; echo "the emulator ended"; exit 1; }
  sleep 2
done
[[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] ||
  { tail -20 "$log"; echo "the tablet did not start"; exit 1; }
adb shell settings put system screen_off_timeout 1800000
# As many points as before, a quarter of the pixels: a processor draws them here.
adb shell wm size 1280x800
adb shell wm density 160
# (Else the system explains the full screen over the first app that uses it, once.)
adb shell settings put secure immersive_mode_confirmations confirmed
# (After it has started, Android puts on its colours, and every window is made anew for that.)
sleep 25
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
adb shell getprop ro.build.version.release
