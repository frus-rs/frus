#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
#
# Passive-inspection hardening check (milestone 876).
#
# Proves that `frus::obfuscated!` actually removes a string from a release binary. It builds a
# tiny program TWICE around one sentinel URL — once with the URL as a plain literal, once wrapped
# in `obfuscated!` — in release, and greps the artifacts:
#
#   - the sentinel (and 6+ char chunks of its host and path) MUST appear in the plain build;
#   - none of them may appear in the obfuscated build.
#
# It checks the desktop executable and the `.wasm` by default. Pass `--apk <file>` to also grep
# the `.so` inside a release APK (desktop host cannot build the Android `.so` without the NDK; on
# a machine that can, build the APK first and point this at it).
#
# Usage:  scripts/strings-hardening-check.sh [--apk path/to/release.apk]
#
# The program depends only on `frus-macros`, whose generated code names only `::std`, so the build
# is small and needs none of frus's graphics stack.

set -euo pipefail

SENTINEL="https://sentinel-passive-check.example/secret-path"
# 6+ character chunks of the host and the path; none may survive obfuscation.
CHUNKS=("sentinel-passive-check" "secret-path" "sentinel" "secret-")

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
MACROS_DIR="$REPO_ROOT/crates/frus-macros"
# On Git Bash / MSYS the cargo that runs is the Windows one, which needs a Windows path in the
# manifest, not the POSIX `/d/...` form (it reads that as `D:\<cwd>\d\...`).
if command -v cygpath >/dev/null 2>&1; then
  MACROS_DIR="$(cygpath -w "$MACROS_DIR")"
fi

APK=""
while [ $# -gt 0 ]; do
  case "$1" in
    --apk) APK="${2:-}"; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export CARGO_TARGET_DIR="$WORK/target"
export CARGO_INCREMENTAL=0

# `grep -a` searches the raw bytes for a literal substring; `strings` is not needed and is often
# absent on Windows. Returns 0 if the needle is present.
present() { grep -a -F -q -- "$2" "$1"; }

write_manifest() {
  local name="$1" dir="$WORK/$1"
  mkdir -p "$dir/src"
  cat > "$dir/Cargo.toml" <<EOF
[package]
name = "$name"
version = "0.0.0"
edition = "2021"
publish = false

[dependencies]
# Single-quoted (a TOML literal string) so a Windows path's backslashes are not escapes.
frus-macros = { path = '$MACROS_DIR' }

[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true

# Detached from any surrounding workspace.
[workspace]
EOF
}

make_probe() {
  # $1 = crate name, $2 = the expression that yields the URL string
  local name="$1" expr="$2"
  write_manifest "$name"
  cat > "$WORK/$name/src/main.rs" <<EOF
fn main() {
    let url: &str = $expr;
    // black_box keeps the value (and so the cipher bytes feeding its decode) from being
    // optimised away, without it ever being written out as plain text.
    let n = std::hint::black_box(url).len();
    std::process::exit((n & 0x7f) as i32);
}
EOF
}

# A probe built around `#[obfuscate_strings]`, not the direct macro. It exercises the two leak
# shapes a token-level walker got wrong: a literal in a `-> &'static str` accessor (which was
# passed through as if it were a `static` item) and a `match` on `&str` (whose pattern must stay
# a pattern, or the build does not compile). The sentinel lives in the accessor's body, so it
# must be absent from the obfuscated binary; the match proves the pattern case compiles.
make_attr_probe() {
  local name="$1"
  write_manifest "$name"
  cat > "$WORK/$name/src/main.rs" <<EOF
#[frus_macros::obfuscate_strings]
mod endpoints {
    /// A documented accessor — the \`///\` is \`#[doc = "..."]\`, which must not be rewritten.
    #[deprecated = "an attribute value is a literal, not an expression"]
    pub fn base() -> &'static str {
        "$SENTINEL"
    }
    pub fn classify(input: &str) -> u8 {
        match input {
            "alpha" => 1,
            _ => 0,
        }
    }
}

fn main() {
    let n = std::hint::black_box(endpoints::base()).len()
        + std::hint::black_box(endpoints::classify("alpha")) as usize;
    std::process::exit((n & 0x7f) as i32);
}
EOF
}

# Probes around `#[frus::env]` (milestone 967): the sentinel is the build's value
# `FRUS_DEFINE_URL`, as `frus run --define URL=…` or a `.env` gives it, read once as a plain
# field (it must show) and once as an `#[obfuscate]`d one (it must not), as a `&'static str` and
# as a `String`.
make_env_probe() {
  # $1 = crate name, $2 = the field's attributes
  local name="$1" attrs="$2"
  write_manifest "$name"
  cat > "$WORK/$name/src/main.rs" <<EOF
#[frus_macros::env]
struct Env {
    $attrs
    url: &'static str,
    $attrs
    #[key("URL")]
    owned: String,
}

fn main() {
    let env = Env::get();
    let n = std::hint::black_box(env.url).len() + std::hint::black_box(&env.owned).len();
    std::process::exit((n & 0x7f) as i32);
}
EOF
}

# Probes around `embed_asset!` (milestone 968): an SVG whose text is the sentinel, in the
# probe's `assets/`, embedded plain (it must show) and with `obfuscate` (it must not). The
# `include_bytes!` the obfuscated form keeps for cargo's sake must not bring the file back.
make_asset_probe() {
  # $1 = crate name, $2 = the macro's extra argument
  local name="$1" extra="$2"
  write_manifest "$name"
  mkdir -p "$WORK/$name/assets"
  printf '<svg xmlns="http://www.w3.org/2000/svg"><text>%s</text></svg>\n' "$SENTINEL" \
    > "$WORK/$name/assets/mark.svg"
  cat > "$WORK/$name/src/main.rs" <<EOF
fn main() {
    let bytes: &'static [u8] = frus_macros::embed_asset!("assets/mark.svg"$extra);
    let n = std::hint::black_box(bytes).len();
    std::process::exit((n & 0x7f) as i32);
}
EOF
}

build() {
  # $1 = crate dir name, $2 = cargo target triple ("" for host)
  local name="$1" triple="$2"
  if [ -n "$triple" ]; then
    ( cd "$WORK/$name" && cargo build --release --quiet --target "$triple" )
  else
    ( cd "$WORK/$name" && cargo build --release --quiet )
  fi
}

fail=0

check_artifact() {
  # $1 = label, $2 = plain artifact, $3 = obfuscated artifact
  local label="$1" plain="$2" obf="$3"
  echo "=== $label ==="
  if [ ! -f "$plain" ] || [ ! -f "$obf" ]; then
    echo "  SKIP: artifact missing ($plain / $obf)"
    return
  fi
  # The plain build must show the sentinel (sanity: the test can see the string at all).
  if present "$plain" "$SENTINEL"; then
    echo "  plain build: sentinel PRESENT (as expected)"
  else
    echo "  plain build: sentinel ABSENT — the check cannot see it; aborting" ; fail=1 ; return
  fi
  # The obfuscated build must show none of the sentinel or its chunks.
  local leaked=0
  if present "$obf" "$SENTINEL"; then echo "  obfuscated build: FULL SENTINEL LEAKED"; leaked=1; fi
  for c in "${CHUNKS[@]}"; do
    if present "$obf" "$c"; then echo "  obfuscated build: chunk leaked: $c"; leaked=1; fi
  done
  if [ "$leaked" -eq 0 ]; then
    echo "  obfuscated build: sentinel and all chunks ABSENT (PASS)"
    echo "  sizes: plain=$(wc -c < "$plain") obf=$(wc -c < "$obf") bytes"
  else
    fail=1
  fi
}

make_probe      plain_probe '"'"$SENTINEL"'"'
make_probe      obf_probe   'frus_macros::obfuscated!("'"$SENTINEL"'")'
make_attr_probe attr_probe
make_env_probe  env_plain_probe ''
make_env_probe  env_obf_probe   '#[obfuscate]'
make_asset_probe asset_plain_probe ''
make_asset_probe asset_obf_probe   ', obfuscate'
# The value the env probes read, as `frus run --define URL=…` sets it.
export FRUS_DEFINE_URL="$SENTINEL"

HOST_EXT=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) HOST_EXT=".exe" ;; esac

echo "Building desktop (host) release probes..."
build plain_probe ""
build obf_probe ""
build attr_probe ""
build env_plain_probe ""
build env_obf_probe ""
build asset_plain_probe ""
build asset_obf_probe ""
check_artifact "desktop executable — embed_asset!(…, obfuscate)" \
  "$CARGO_TARGET_DIR/release/asset_plain_probe$HOST_EXT" \
  "$CARGO_TARGET_DIR/release/asset_obf_probe$HOST_EXT"
check_artifact "desktop executable — #[frus::env] #[obfuscate]" \
  "$CARGO_TARGET_DIR/release/env_plain_probe$HOST_EXT" \
  "$CARGO_TARGET_DIR/release/env_obf_probe$HOST_EXT"
check_artifact "desktop executable — obfuscated!()" \
  "$CARGO_TARGET_DIR/release/plain_probe$HOST_EXT" \
  "$CARGO_TARGET_DIR/release/obf_probe$HOST_EXT"
check_artifact "desktop executable — #[obfuscate_strings]" \
  "$CARGO_TARGET_DIR/release/plain_probe$HOST_EXT" \
  "$CARGO_TARGET_DIR/release/attr_probe$HOST_EXT"

if rustup target list --installed 2>/dev/null | grep -q '^wasm32-unknown-unknown$'; then
  echo "Building wasm32 release probes..."
  build plain_probe wasm32-unknown-unknown
  build obf_probe wasm32-unknown-unknown
  build attr_probe wasm32-unknown-unknown
  build env_plain_probe wasm32-unknown-unknown
  build env_obf_probe wasm32-unknown-unknown
  build asset_plain_probe wasm32-unknown-unknown
  build asset_obf_probe wasm32-unknown-unknown
  check_artifact "wasm32 .wasm — embed_asset!(…, obfuscate)" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/asset_plain_probe.wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/asset_obf_probe.wasm"
  check_artifact "wasm32 .wasm — #[frus::env] #[obfuscate]" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/env_plain_probe.wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/env_obf_probe.wasm"
  check_artifact "wasm32 .wasm — obfuscated!()" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/plain_probe.wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/obf_probe.wasm"
  check_artifact "wasm32 .wasm — #[obfuscate_strings]" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/plain_probe.wasm" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/attr_probe.wasm"
else
  echo "=== wasm32 .wasm ==="
  echo "  SKIP: wasm32-unknown-unknown target not installed (rustup target add wasm32-unknown-unknown)"
fi

if [ -n "$APK" ]; then
  echo "=== Android .so (from $APK) ==="
  if [ ! -f "$APK" ]; then
    echo "  SKIP: APK not found"
  else
    so_leak=0
    # List the .so members and grep each for the sentinel and its chunks.
    for so in $(unzip -Z1 "$APK" 2>/dev/null | grep '\.so$'); do
      unzip -p "$APK" "$so" > "$WORK/apk_lib.so"
      if present "$WORK/apk_lib.so" "$SENTINEL"; then echo "  $so: FULL SENTINEL LEAKED"; so_leak=1; fi
      for c in "${CHUNKS[@]}"; do
        if present "$WORK/apk_lib.so" "$c"; then echo "  $so: chunk leaked: $c"; so_leak=1; fi
      done
    done
    if [ "$so_leak" -eq 0 ]; then
      echo "  sentinel and all chunks ABSENT from every .so (PASS)"
    else
      fail=1
    fi
  fi
fi

echo
if [ "$fail" -eq 0 ]; then
  echo "RESULT: PASS — the sentinel is absent from every obfuscated artifact."
else
  echo "RESULT: FAIL — a sentinel string survived obfuscation (see above)."
fi
exit "$fail"
