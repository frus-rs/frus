// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The desktop binary: the grid in a window.

#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
fn main() -> frus::anyhow::Result<()> {
    frus_lottie_frames::run()
}

#[cfg(any(target_os = "android", target_arch = "wasm32"))]
fn main() {}
