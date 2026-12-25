#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
#
# Installs the `frus` tool, its hot-reload engine and the dependencies every application shares,
# on macOS and Linux:
#
#     curl -fsSL https://raw.githubusercontent.com/frus-rs/frus/master/scripts/install.sh | sh
set -eu

if ! command -v cargo > /dev/null 2>&1; then
    echo "frus needs Rust: install it from https://rustup.rs, then run this again." >&2
    exit 1
fi
cargo install frus-cli --locked
# Where cargo puts programs, which a new installation of Rust may not have on the PATH yet.
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
# The engine, and the dependencies every application shares: several minutes, once.
frus precache || echo "Not everything is ready yet: the first \`frus run\` does the rest." >&2
echo "Ready: frus create my_app"
