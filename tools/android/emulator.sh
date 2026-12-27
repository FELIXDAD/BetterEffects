#!/usr/bin/env bash
# Starts an Android tablet on a machine without a screen and waits for it (GitHub's Ubuntu, or any
# Linux with KVM and the Android SDK).
set -euo pipefail
image="system-images;android-34;google_apis;x86_64"
bin="$ANDROID_HOME/cmdline-tools/latest/bin"
yes | "$bin/sdkmanager" --install "$image" emulator platform-tools >/dev/null 2>&1 || true
echo no | "$bin/avdmanager" create avd --force -n bae -k "$image" -d pixel_tablet >/dev/null
nohup "$ANDROID_HOME/emulator/emulator" -avd bae -no-window -no-audio -no-boot-anim -no-snapshot \
  -gpu swiftshader_indirect -memory 4096 -cores 4 > "${1:-emulator.txt}" 2>&1 &
export PATH="$ANDROID_HOME/platform-tools:$PATH"
timeout 300 adb wait-for-device
for _ in $(seq 150); do
  [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
  sleep 2
done
adb shell settings put system screen_off_timeout 1800000
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
adb shell getprop ro.build.version.release
