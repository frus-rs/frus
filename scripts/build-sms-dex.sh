#!/usr/bin/env bash
#
# Compile the SMS codes' Google Play services half (FrusSms.java, milestone 1022) into a dex of
# its own, which frus-shell embeds only with its `sms-code` feature: an application that reads
# no SMS carries none of it. Only re-run this when the Java file changes; the resulting dex is
# checked in (crates/frus-shell/assets/frus_sms.dex) so that a build never needs javac.
#
# The class is compiled against the public API of Google Play services' SMS libraries
# (downloaded here, not bundled): the libraries themselves are put into the application's
# package by `frus build`, at the version `PLAY_SMS_MARKER` names in
# crates/frus-shell/src/sms_code/android.rs.
#
# Usage (WSL or Git Bash, with a JDK and the Android SDK):  bash scripts/build-sms-dex.sh
set -eu

PHONE=18.1.0
BASE=18.5.0
BASEMENT=18.4.0
TASKS=18.2.0
SDK="${ANDROID_HOME:-/root/android-sdk}"
BUILD_TOOLS="$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)"
PLATFORM="$SDK/platforms/android-34/android.jar"
MAVEN=https://dl.google.com/dl/android/maven2/com/google/android/gms

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVA_DIR="$ROOT/crates/frus-shell/java/dev/frus/sms"
OUT_DIR="$(mktemp -d)"
# Git Bash: the JDK wants Windows paths, separated by semicolons.
SEP=":"
if command -v cygpath >/dev/null 2>&1; then
    OUT_DIR="$(cygpath -m "$OUT_DIR")"
    PLATFORM="$(cygpath -m "$PLATFORM")"
    BUILD_TOOLS="$(cygpath -m "$BUILD_TOOLS")"
    SEP=";"
fi
trap 'rm -rf "$OUT_DIR"' EXIT

CP="$PLATFORM"
for library in "play-services-auth-api-phone:$PHONE" "play-services-base:$BASE" \
    "play-services-basement:$BASEMENT" "play-services-tasks:$TASKS"; do
    name="${library%%:*}"
    version="${library##*:}"
    curl --fail --silent --location --output "$OUT_DIR/$name.aar" \
        "$MAVEN/$name/$version/$name-$version.aar"
    (cd "$OUT_DIR" && unzip -q -o "$name.aar" classes.jar && mv classes.jar "$name.jar")
    CP="$CP$SEP$OUT_DIR/$name.jar"
done

javac --release 8 -cp "$CP" -d "$OUT_DIR/classes" "$JAVA_DIR"/*.java
mkdir -p "$OUT_DIR/dex"
LIBS=""
for jar in "$OUT_DIR"/*.jar; do
    LIBS="$LIBS --classpath $jar"
done
# shellcheck disable=SC2086
java -cp "$BUILD_TOOLS/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 24 \
    --lib "$PLATFORM" $LIBS --output "$OUT_DIR/dex" "$OUT_DIR"/classes/dev/frus/sms/*.class

mkdir -p "$ROOT/crates/frus-shell/assets"
cp "$OUT_DIR/dex/classes.dex" "$ROOT/crates/frus-shell/assets/frus_sms.dex"
echo "OK: $(wc -c < "$ROOT/crates/frus-shell/assets/frus_sms.dex") bytes"
