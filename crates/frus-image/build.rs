// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `cfg` aliases for AVIF (milestone 973).
//!
//! - `avif_platform`: rav1d builds here on a stable compiler. It does not on the web
//!   (`wasm32-unknown-unknown`), nor on 32-bit ARM and RISC-V, where it asks for a nightly
//!   feature. `Cargo.toml` leaves rav1d out on the same targets.
//! - `avif`: the `avif` feature is on and the platform has rav1d, so AVIF is decoded.

fn main() {
    println!("cargo::rustc-check-cfg=cfg(avif_platform)");
    println!("cargo::rustc-check-cfg=cfg(avif)");
    let family = std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap_or_default();
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let platform = !family.split(',').any(|f| f == "wasm")
        && !matches!(arch.as_str(), "arm" | "riscv32" | "riscv64");
    if platform {
        println!("cargo::rustc-cfg=avif_platform");
        if std::env::var_os("CARGO_FEATURE_AVIF").is_some() {
            println!("cargo::rustc-cfg=avif");
        }
    }
}
