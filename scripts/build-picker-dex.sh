#!/usr/bin/env bash
#
# Compile the file and photo pickers' Android half (FrusPicker.java, milestone 907) into a dex
# of its own, which frus-shell embeds only with its `file-picker` feature: an application that
# picks no files carries none of it. Only re-run this when the Java file changes; the resulting dex is
# checked in (crates/frus-shell/assets/frus_picker.dex) so that `cargo apk` never needs javac.
#
# Usage (inside WSL):  bash scripts/build-picker-dex.sh
set -eu

SDK="${ANDROID_HOME:-/root/android-sdk}"
BUILD_TOOLS="$SDK/build-tools/34.0.0"
PLATFORM="$SDK/platforms/android-34/android.jar"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
JAVA_DIR="$ROOT/crates/frus-shell/java/dev/frus/picker"
OUT_DIR="$(mktemp -d)"
trap 'rm -rf "$OUT_DIR"' EXIT

javac --release 8 -cp "$PLATFORM" -d "$OUT_DIR/classes" "$JAVA_DIR"/*.java
mkdir -p "$OUT_DIR/dex"
"$BUILD_TOOLS/d8" --release --min-api 24 --output "$OUT_DIR/dex" \
    "$OUT_DIR"/classes/dev/frus/picker/*.class

mkdir -p "$ROOT/crates/frus-shell/assets"
cp "$OUT_DIR/dex/classes.dex" "$ROOT/crates/frus-shell/assets/frus_picker.dex"
echo "OK: $(stat -c%s "$ROOT/crates/frus-shell/assets/frus_picker.dex") bytes"
