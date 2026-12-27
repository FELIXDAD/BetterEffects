#!/usr/bin/env bash
# Signs an APK for release, in the place of its trial signature:
#   ANDROID_KEYSTORE=<key file> tools/android/sign.sh BAE-0.2.8-aarch64-android.apk
# The password is asked for, or taken from ANDROID_KEYSTORE_PASSWORD. Whoever installed a BAE
# signed with this key can only update to one signed with it: without the file and its password
# there is no next version for them. It is made once, outside the repository, and copied to a
# safe place:
#   keytool -genkeypair -keystore bae-android.p12 -storetype PKCS12 -alias bae \
#     -keyalg RSA -keysize 4096 -validity 20000 -dname "CN=BAE"
# Needs Java 17 and the build tools of the Android SDK (ANDROID_HOME); both exist for macOS.
set -euo pipefail
apk="${1:?the APK}"
key="${ANDROID_KEYSTORE:?the file with the key}"
sdk="${ANDROID_HOME:?the folder of the Android SDK}"
tools="$sdk/build-tools/$(ls "$sdk/build-tools" | sort -V | tail -1)"
password=()
[[ -z "${ANDROID_KEYSTORE_PASSWORD:-}" ]] || password=(--ks-pass env:ANDROID_KEYSTORE_PASSWORD)
"$tools/apksigner" sign --ks "$key" "${password[@]}" --v4-signing-enabled false "$apk"
"$tools/apksigner" verify --print-certs "$apk"
