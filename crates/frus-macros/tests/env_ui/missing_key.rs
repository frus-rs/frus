// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// A required key nobody gives stops the build, naming it.
#[frus_macros::env]
struct Env {
    frus_test_env_required: &'static str,
}

fn main() {
    let _ = Env::get();
}
