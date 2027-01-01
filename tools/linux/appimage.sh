#!/usr/bin/env bash
# A type-2 AppImage made from the same directory as the tarball. No host
# libraries, codecs or fonts are collected. Do not execute a downloaded tool.
set -euo pipefail
stage="$(realpath "${1:?xtask dist staging directory}")"
test -x "$stage/bae"
image="$stage.AppImage"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
start="$(date +%s%N)"
app="$tmp/AppDir"
cp -a "$stage" "$app"
cp "$app/share/applications/io.github.felixdad.bae.desktop" "$app/"
cp "$app/share/icons/hicolor/scalable/apps/bae.svg" "$app/bae.svg"
cp "$app/bae.svg" "$app/.DirIcon"
# Keep the caller's working directory for relative project and render paths.
printf '%s\n' '#!/bin/sh' 'exec "$APPDIR/bae" "$@"' > "$app/AppRun"
chmod 755 "$app/AppRun"

get() {
  curl -q --proto '=https' --proto-redir '=https' --fail --location --silent --show-error \
    --retry 3 --max-time 120 --output "$2" "$1"
  printf '%s  %s\n' "$3" "$2" | sha256sum --check
}
get 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64' \
  "$tmp/runtime" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
get 'https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE' \
  "$app/ThirdPartyNotices/AppImage-runtime.txt" aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1
test "$(stat -c %s "$tmp/runtime")" = 944632
official=()
if jq -e '.official == true' "$stage/files.json" >/dev/null; then official=(--official); fi
python3 tools/linux/check_payload.py "$app"
cargo xtask list "$app" "${official[@]}"
mksquashfs "$app" "$tmp/payload" -noappend -all-root -comp zstd -no-progress
cat "$tmp/runtime" "$tmp/payload" > "$image"
chmod 755 "$image"
end="$(date +%s%N)"
tar_size="$(stat -c %s "$stage.tar.gz")"
size="$(stat -c %s "$image")"
printf 'Linux tar.gz %s bytes, AppImage %s bytes (%+d vs tar.gz), additional packaging %s ms\n' \
  "$tar_size" "$size" "$((size - tar_size))" "$(((end - start) / 1000000))" | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
if (( ${#official[@]} )); then cargo xtask list --check "$image" "$stage.tar.gz"; fi
