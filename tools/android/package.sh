#!/usr/bin/env bash
# Packs the built library with the SDK's own tools (no Gradle):
#   tools/android/package.sh <aarch64|x86_64> [<folder with licences>]
# → <target>/dist/BAE-<version>-<arch>-android.apk
# Signed with a key made on the spot, which is for trying it out only: the next one is another,
# and Android then wants the installed BAE removed first. For a release: tools/android/sign.sh.
set -euo pipefail
arch="${1:?aarch64 or x86_64}"
notices="${2:-}"
[[ -z "$notices" ]] || notices="$(cd "$notices" && pwd)"
cd "$(dirname "$0")/../.."
case "$arch" in aarch64) abi=arm64-v8a ;; x86_64) abi=x86_64 ;; *) exit 2 ;; esac
target="${CARGO_TARGET_DIR:-target}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# 0.2.8 is 20800: a later version has to have a higher one.
IFS=.- read -r major minor patch _ <<< "$version"
code="${VERSION_CODE:-$((major * 1000000 + minor * 10000 + patch * 100))}"
sdk="${ANDROID_HOME:?the folder of the Android SDK}"
newest() { ls "$1" | grep -E "$2" | sort -V | tail -1; }
tools="$sdk/build-tools/$(newest "$sdk/build-tools" '^[0-9.]+$')"
platform="$sdk/platforms/$(newest "$sdk/platforms" '^android-[0-9.]+$')/android.jar"
work="$target/apk-$abi"
rm -rf "$work"
mkdir -p "$work"/{gen,classes,dex,root/lib/$abi,root/assets/licenses} "$target/dist"

"$tools/aapt2" compile --dir apps/bae/android/res -o "$work/res.zip"
"$tools/aapt2" link -I "$platform" --manifest apps/bae/android/AndroidManifest.xml \
  --min-sdk-version 30 --target-sdk-version 34 --version-code "$code" --version-name "$version" \
  --java "$work/gen" -o "$work/base.apk" "$work/res.zip"
find apps/bae/android/java "$work/gen" -name '*.java' > "$work/sources.txt"
javac -nowarn --release 11 -encoding UTF-8 -classpath "$platform" -d "$work/classes" "@$work/sources.txt"
find "$work/classes" -name '*.class' > "$work/classes.txt"
"$tools/d8" --release --min-api 30 --lib "$platform" --output "$work/dex" "@$work/classes.txt"

cp "$target/$arch-linux-android/release/libbae_android.so" "$work/root/lib/$abi/"
cp "$work/dex/classes.dex" "$work/root/"
cp LICENSE "$work/root/assets/licenses/BAE.txt"
[[ -z "$notices" ]] || cp -R "$notices/." "$work/root/assets/licenses/"
(cd "$work/root" && zip -9 -qr ../base.apk .)
"$tools/zipalign" -f -p 4 "$work/base.apk" "$work/aligned.apk"

keytool -genkeypair -keystore "$work/trial.p12" -storetype PKCS12 -storepass android -alias bae \
  -keyalg RSA -keysize 2048 -validity 365 -dname "CN=BAE trial" 2>/dev/null
out="$target/dist/BAE-$version-$arch-android.apk"
"$tools/apksigner" sign --ks "$work/trial.p12" --ks-pass pass:android --v4-signing-enabled false \
  --out "$out" "$work/aligned.apk"
"$tools/apksigner" verify "$out"
rm -rf "$work"
ls -l "$out"
