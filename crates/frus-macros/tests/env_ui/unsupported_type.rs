// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// A type the macro does not read is refused, with what to do instead.
#[frus_macros::env]
struct Env {
    #[default("1,2")]
    sizes: Vec<u8>,
}

fn main() {
    let _ = Env::get();
}
