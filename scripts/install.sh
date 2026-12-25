#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
#
# Installs the `frus` tool and its hot-reload engine on macOS and Linux:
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
frus precache || echo "The hot-reload engine is not installed yet: the first \`frus run\` does it." >&2
echo "Ready: frus create my_app"
