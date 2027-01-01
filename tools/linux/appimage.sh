#!/usr/bin/env bash
# A type-2 AppImage made from the same directory as the tarball. No host
# libraries, codecs or fonts are collected. Do not execute a downloaded tool.
set -euo pipefail
stage="$(cd -P -- "${1:?xtask dist staging directory}" && pwd -P)"
test -x "$stage/bae"
image="$stage.AppImage"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# macOS ships BSD date, stat, cp and Bash 3.2. Do not copy resource forks.
export COPYFILE_DISABLE=1
millis() { python3 -c 'import time; print(time.monotonic_ns() // 1000000)'; }
bytes() { wc -c < "$1" | tr -d '[:space:]'; }
for tool in mksquashfs unsquashfs; do
  command -v "$tool" >/dev/null || {
    echo "$tool is missing. Install squashfs-tools on Linux or brew install squashfs on macOS." >&2
    exit 1
  }
done
start="$(millis)"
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
  python3 - "$2" "$3" <<'PY'
import hashlib, pathlib, sys
file = pathlib.Path(sys.argv[1])
if hashlib.sha256(file.read_bytes()).hexdigest() != sys.argv[2]:
    sys.exit(f"SHA-256 mismatch for {file.name}")
PY
}
get 'https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64' \
  "$tmp/runtime" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
get 'https://raw.githubusercontent.com/AppImage/type2-runtime/20251108/LICENSE' \
  "$app/ThirdPartyNotices/AppImage-runtime.txt" aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1
test "$(bytes "$tmp/runtime")" = 944632
official="$(python3 -c 'import json,sys; print(int(json.load(open(sys.argv[1]))["official"]))' "$stage/files.json")"
python3 tools/linux/check_payload.py "$app"
if [[ "$official" = 1 ]]; then
  cargo xtask list "$app" --official
else
  cargo xtask list "$app"
fi
mksquashfs "$app" "$tmp/payload" -noappend -all-root -no-xattrs -comp zstd -no-progress
cat "$tmp/runtime" "$tmp/payload" > "$image"
chmod 755 "$image"
end="$(millis)"
tar_size="$(bytes "$stage.tar.gz")"
size="$(bytes "$image")"
printf 'Linux tar.gz %s bytes, AppImage %s bytes (%+d vs tar.gz), additional packaging %s ms\n' \
  "$tar_size" "$size" "$((size - tar_size))" "$((end - start))" | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}"
if [[ "$official" = 1 ]]; then cargo xtask list --check "$image" "$stage.tar.gz"; fi
