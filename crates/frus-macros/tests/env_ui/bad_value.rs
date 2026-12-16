// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// A value that is not the field's type stops the build: cargo sets the package's name, which is
// no number.
#[frus_macros::env(prefix = "CARGO_PKG_")]
struct Package {
    name: u16,
}

fn main() {
    let _ = Package::get();
}
