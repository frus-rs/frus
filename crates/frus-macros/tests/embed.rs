// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `embed_asset!` (milestone 968) end to end: the generated code is std-only. The files are this
//! crate's own, named from its root as an application names `assets/…`.

#[test]
fn a_file_is_its_bytes_plain_or_obfuscated() {
    let plain: &'static [u8] = frus_macros::embed_asset!("README.md");
    assert_eq!(plain, include_bytes!("../README.md"));

    let hidden: &'static [u8] = frus_macros::embed_asset!("README.md", obfuscate);
    assert_eq!(hidden, plain);
    let source: &'static [u8] = frus_macros::embed_asset!("src/lib.rs", obfuscate);
    assert_eq!(source, include_bytes!("../src/lib.rs"));
}

#[test]
fn an_obfuscated_file_is_decrypted_once() {
    fn site() -> &'static [u8] {
        frus_macros::embed_asset!("README.md", obfuscate,)
    }
    // The same address each time: the widgets' stores key embedded bytes by address.
    assert!(std::ptr::eq(site(), site()));
}

#[test]
fn binary_bytes_survive() {
    // A binary file of the repository: the frus logo the CLI ships as the default icon.
    let png: &'static [u8] = frus_macros::embed_asset!(
        "../frus-cli/template/res/mipmap-mdpi/ic_launcher.png",
        obfuscate
    );
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        png,
        include_bytes!("../../frus-cli/template/res/mipmap-mdpi/ic_launcher.png")
    );
}
