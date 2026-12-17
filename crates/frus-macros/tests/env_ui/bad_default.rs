// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// A default that is not the field's type is refused where it is written.
#[frus_macros::env]
struct Env {
    #[default("lots")]
    retries: u16,
}

fn main() {
    let _ = Env::get();
}
