#!/usr/bin/env bash
#
# Compile the SMS codes' half that is Android's own (FrusSmsToken.java, milestone 1023) into a
# dex of its own, which frus-shell embeds with its `sms-token` feature (`sms-code` turns it on
# too). Only re-run this when the Java file changes; the resulting dex is checked in
# (crates/frus-shell/assets/frus_sms_token.dex) so that a build never needs javac.
#
# Usage (WSL or Git Bash, with a JDK and the Android SDK):  bash scripts/build-sms-token-dex.sh
set -eu

SDK="${ANDROID_HOME:-/root/android-sdk}"
BUILD_TOOLS="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
PLATFORM="$SDK/platforms/android-34/android.jar"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVA_DIR="$ROOT/crates/frus-shell/java/dev/frus/smstoken"
OUT_DIR="$(mktemp -d)"
# Git Bash: the JDK wants Windows paths.
if command -v cygpath >/dev/null 2>&1; then
    OUT_DIR="$(cygpath -m "$OUT_DIR")"
    PLATFORM="$(cygpath -m "$PLATFORM")"
    BUILD_TOOLS="$(cygpath -m "$BUILD_TOOLS")"
fi
trap 'rm -rf "$OUT_DIR"' EXIT

javac --release 8 -cp "$PLATFORM" -d "$OUT_DIR/classes" "$JAVA_DIR"/*.java
mkdir -p "$OUT_DIR/dex"
java -cp "$BUILD_TOOLS/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 24 \
    --lib "$PLATFORM" --output "$OUT_DIR/dex" "$OUT_DIR"/classes/dev/frus/smstoken/*.class

cp "$OUT_DIR/dex/classes.dex" "$ROOT/crates/frus-shell/assets/frus_sms_token.dex"
echo "OK: $(wc -c < "$ROOT/crates/frus-shell/assets/frus_sms_token.dex") bytes"
