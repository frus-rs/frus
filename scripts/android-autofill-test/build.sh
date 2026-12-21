#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
#
# Builds a test-only Android autofill service that offers one made-up credential
# (tester@example.com / test-password-123, and 123456 for a one-time code) to every form
# with an account, password or code field, and logs under the tag FrusTestAutofill what it
# was shown and what it decided. Real devices' services log nothing, so this is how a
# frus form's autofill is checked end to end on an emulator (milestone 987).
#
#   bash scripts/android-autofill-test/build.sh [out.apk]
#   adb install -r out.apk
#   adb shell settings put secure autofill_service dev.frus.testautofill/.FixedAutofillService
#   adb logcat -s FrusTestAutofill
#
# Needs a JDK (javac) and the Android SDK (ANDROID_HOME, or the default location), with a
# platform and build-tools installed. Signed with the debug keystore. Never install it on a
# phone someone uses: it offers its made-up credential to every application.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/build/frus-test-autofill.apk}"
sdk="${ANDROID_HOME:-${LOCALAPPDATA:-$HOME/AppData/Local}/Android/Sdk}"
platform="$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)"
tools="$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)"
exe=""
[ -e "$tools/aapt2.exe" ] && exe=".exe"
bat=""
[ -e "$tools/d8.bat" ] && bat=".bat"
keystore="${DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}"

work="$here/build"
rm -rf "$work/classes" "$work/dex" "$work/unsigned.apk" "$work/aligned.apk"
mkdir -p "$work/classes" "$work/dex" "$(dirname "$out")"

javac --release 8 -nowarn -cp "$platform/android.jar" -d "$work/classes" \
    "$here/src/dev/frus/testautofill/FixedAutofillService.java" 2>&1 | grep -v "^warning\|^Note\|^1 warning" || true
"$tools/d8$bat" --release --lib "$platform/android.jar" --output "$work/dex" \
    $(find "$work/classes" -name '*.class')
"$tools/aapt2$exe" link -o "$work/unsigned.apk" -I "$platform/android.jar" \
    --manifest "$here/AndroidManifest.xml"
(cd "$work/dex" && jar -uMf "$work/unsigned.apk" classes.dex)
"$tools/zipalign$exe" -f 4 "$work/unsigned.apk" "$work/aligned.apk"
"$tools/apksigner$bat" sign --ks "$keystore" --ks-pass pass:android --out "$out" "$work/aligned.apk"
echo "built $out"
