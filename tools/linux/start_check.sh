#!/usr/bin/env bash
# Installs a Linux package as a user does and tries it in a real window:
#   tools/linux/start_check.sh BAE-0.2.8-x86_64-linux.tar.gz <folder for pictures and logs>
# In a virtual X display with Mesa's software Vulkan driver, so it runs on a machine without a
# screen and a graphics card. Needs xvfb, xdotool, imagemagick and mesa-vulkan-drivers.
set -euo pipefail
package="$(realpath "${1:?the package}")"
mkdir -p "${2:?a folder}"
out="$(realpath "$2")"
work="$(mktemp -d)"
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
export HOME="$work/home" PREFIX="$work/prefix" BAE_HOME="$work/bae" RUST_BACKTRACE=1
export VK_LOADER_DRIVERS_SELECT='*lvp*' DISPLAY=:97
unset WAYLAND_DISPLAY
export XDG_DATA_HOME="$PREFIX/share" XDG_CONFIG_HOME="$HOME/.config"
export PATH="$PREFIX/bin:$PATH"
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$work/package"

echo "== installs"
tar -xzf "$package" -C "$work/package"
"$work"/package/*/install.sh
bae="$PREFIX/bin/bae"
"$bae" --version
ldd "$(readlink -f "$bae")" | tee "$out/libraries.txt"
if grep -q "not found" "$out/libraries.txt"; then exit 1; fi
image="${package%.tar.gz}.AppImage"
if [[ -f "$image" ]]; then
  cp "$image" "$work/Editor.AppImage"
  chmod +x "$work/Editor.AppImage"
  APPIMAGE_EXTRACT_AND_RUN=1 "$work/Editor.AppImage" --version
  APPIMAGE_EXTRACT_AND_RUN=1 "$work/Editor.AppImage" --headless --smoke-test 2
fi

echo "== draws without a window"
"$bae" --headless --smoke-test 30

echo "== opens its window"
Xvfb "$DISPLAY" -screen 0 1600x1000x24 >/dev/null 2>&1 &
for _ in $(seq 50); do xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep 0.2; done
LANG=zh_CN.UTF-8 "$bae" >"$out/said.txt" 2>&1 &
bae_pid=$!
window=""
for _ in $(seq 120); do
  kill -0 "$bae_pid" 2>/dev/null || { echo "BAE ended"; tail -40 "$out/said.txt"; exit 1; }
  window="$(xdotool search --onlyvisible --name 'BAE' 2>/dev/null | head -1 || true)"
  [[ -n "$window" ]] && break
  sleep 0.5
done
[[ -n "$window" ]] || { echo "no window"; tail -40 "$out/said.txt"; exit 1; }
xdotool windowsize "$window" 1600 1000 windowmove "$window" 0 0
shot() { sleep "${2:-2}"; import -window root "$out/$1.png"; }
shot 1-start 12
colours="$(identify -format %k "$out/1-start.png")"
[[ "$colours" -gt 50 ]] || { echo "an empty window ($colours colours)"; exit 1; }

if grep -Fq 'Plugin bae-aex-runner could not be loaded' "$out/said.txt"; then
  echo "unexpected AE host warning on Linux"
  exit 1
fi

echo "== its menus open"
xdotool mousemove 24 12 sleep 0.5 click 1
shot 2-menu
xdotool mousemove 24 60
shot 3-line 1
different="$(compare -metric AE "$out/1-start.png" "$out/2-menu.png" null: 2>&1 | grep -o '^[0-9]*' || true)"
[[ "${different:-0}" -gt 5000 ]] || { echo "no menu came ($different pixels)"; exit 1; }
xdotool key Escape
shot 4-closed 1

echo "== it closes"
xdotool windowfocus "$window" sleep 0.3 key ctrl+q
for _ in $(seq 60); do kill -0 "$bae_pid" 2>/dev/null || break; sleep 0.25; done
if kill -0 "$bae_pid" 2>/dev/null; then echo "BAE does not close"; exit 1; fi
code=0; wait "$bae_pid" || code=$?
echo "ended with $code"
[[ "$code" -eq 0 ]] || { tail -40 "$out/said.txt"; exit 1; }
cp "$BAE_HOME"/logs/*.log "$out/" 2>/dev/null || true
if compgen -G "$BAE_HOME/logs/crashes/crash-*" >/dev/null; then exit 1; fi
[[ -z "$(find "$BAE_HOME" -name session-running)" ]] || { echo "it ended before its end"; exit 1; }
echo "== an offline decoder, media, scripts, MCP and the CLI"
archive=ffmpeg-n8.1.3-1018-g945159fc5b-linux64-lgpl-shared-8.1.tar.xz
digest=179ac9ed630bb93420b17fd21a4c790cf32e10e6a171ea40decff096d103f727
github=https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45
website=https://rimlight.studio/bae/decoders
sites=("$github" "$website")
if [[ "${BAE_CHECK_DECODER_FIRST:-}" == website ]]; then sites=("$website" "$github"); fi
for site in "${sites[@]}"; do
  if curl -q --proto '=https' --proto-redir '=https' -fsSL --max-time 180 "$site/$archive" -o "$work/decoder.tar.xz" &&
     echo "$digest  $work/decoder.tar.xz" | sha256sum -c; then
    printf 'Verified decoder from %s (%s bytes)\n' "$site" "$(stat -c %s "$work/decoder.tar.xz")"
    break
  fi
done
echo "$digest  $work/decoder.tar.xz" | sha256sum -c
decoder="$BAE_HOME/data/Decoders/ffmpeg"
mkdir -p "$decoder"
tar -xJf "$work/decoder.tar.xz" -C "$decoder" --strip-components=1 --no-same-owner --wildcards \
  '*/lib/libavutil.so.60*' '*/lib/libswresample.so.6*' '*/lib/libavcodec.so.62*' '*/lib/libavformat.so.62*' '*/LICENSE.txt'
python3 -B tools/linux/roundtrip.py "$bae" "$out"
ffprobe -v error -select_streams v:0 -show_entries stream=codec_name -of csv=p=0 "$out/shapes.mp4" | grep -Fx h264

echo "== the desktop file association opens the saved project"
export BAE_LANG=zh
movie_window() {
  for _ in $(seq 100); do
    window="$(xdotool search --onlyvisible --name 'Movie' 2>/dev/null | head -1 || true)"
    if [[ -n "$window" ]]; then
      xdotool windowsize "$window" 1600 1000 windowmove "$window" 0 0
      return
    fi
    sleep 0.5
  done
  echo "project did not open"
  return 1
}
gio mime application/x-bae-project io.github.felixdad.bae.desktop
gio open "$out/Movie.bae"
movie_window
shot 5-fonts 5
# The fixture uses ArialMT, normally missing on Ubuntu. Acknowledge the
# Resolve Fonts notice just as a user would before looking at the composition.
xdotool windowfocus "$window" sleep 0.3 key Return
shot 5-reopened 1
xdotool windowfocus "$window" sleep 0.3 key ctrl+q
for _ in $(seq 60); do xdotool getwindowname "$window" >/dev/null 2>&1 || break; sleep 0.25; done
if xdotool getwindowname "$window" > /dev/null 2>&1; then echo "project did not close"; exit 1; fi

echo "== plays the imported movie"
BAE_PLAY_COMP=Movie BAE_PLAY_REPORT=8 timeout 100 "$bae" "$out/Movie.bae" >"$out/play.txt" 2>&1 &
player=$!
movie_window
xdotool windowfocus "$window" sleep 3 key Return
# PlayReport presses Space after the first five seconds.
shot 6-playing 3
wait "$player"
grep -E 'play report: ([1-9][0-9]*[.][0-9]+|0[.][1-9][0-9]*) pictures/s' "$out/play.txt"
echo "== the package works"
