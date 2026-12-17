// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `#[frus::env]` (milestone 964) end to end. The generated code is std-only, so the real
//! expansion runs here without the rest of frus.
//!
//! A test cannot give its own build `--define`s, so the values come from variables cargo sets
//! for every crate it compiles (`CARGO_PKG_*`, read with `prefix`), and from defaults for keys
//! nobody gives. The compile errors are in `tests/env_ui`, checked word for word.

/// Read from what cargo sets for this crate: the same path as `FRUS_DEFINE_*`, another prefix.
#[frus_macros::env(prefix = "CARGO_PKG_")]
struct Package {
    name: &'static str,
    version_major: u16,
    version_minor: u64,
    #[key("VERSION")]
    version: String,
    /// Cargo sets it, empty when the manifest has none: present, so `Some`.
    description: Option<&'static str>,
}

/// Keys no build gives: each field takes its default, or `None`.
#[frus_macros::env]
pub struct Defaults {
    #[default("https://example.com")]
    pub api_url: &'static str,
    #[default("3")]
    pub retries: u16,
    #[default("-40")]
    pub offset: i32,
    #[default("true")]
    pub debug: bool,
    #[default("0.25")]
    pub ratio: f64,
    #[default("owned")]
    pub label: String,
    #[key("FRUS_TEST_ENV_NEVER_SET")]
    pub analytics: Option<&'static str>,
    pub timeout: Option<u32>,
}

#[test]
fn the_fields_are_the_build_s_values_typed() {
    let package = Package::get();
    assert_eq!(package.name, "frus-macros");
    assert_eq!(package.name, env!("CARGO_PKG_NAME"));
    assert_eq!(
        package.version_major,
        env!("CARGO_PKG_VERSION_MAJOR").parse::<u16>().unwrap()
    );
    assert_eq!(
        package.version_minor.to_string(),
        env!("CARGO_PKG_VERSION_MINOR")
    );
    assert_eq!(package.version, env!("CARGO_PKG_VERSION"));
    assert!(package.description.is_some());
    // The same values as constants, usable in a `const`.
    const MAJOR: u16 = Package::VERSION_MAJOR;
    assert_eq!(MAJOR, package.version_major);
    assert_eq!(Package::NAME, "frus-macros");
}

#[test]
fn a_key_not_given_takes_its_default() {
    let env = Defaults::get();
    assert_eq!(env.api_url, "https://example.com");
    assert_eq!(env.retries, 3);
    assert_eq!(env.offset, -40);
    assert!(env.debug);
    assert_eq!(env.ratio, 0.25);
    assert_eq!(env.label, "owned");
    assert_eq!(env.analytics, None);
    assert_eq!(env.timeout, None);
    const RETRIES: u16 = Defaults::RETRIES;
    assert_eq!(RETRIES, 3);
    assert_eq!(Defaults::FRUS_TEST_ENV_NEVER_SET, None);
    assert!(std::ptr::eq(env, Defaults::get()), "made once");
}

/// The same values, obfuscated (milestone 967): stored encrypted, the same once read.
#[frus_macros::env(prefix = "CARGO_PKG_", obfuscate)]
struct Hidden {
    name: &'static str,
    #[key("VERSION")]
    version: String,
    description: Option<&'static str>,
    /// A number stays a constant under the struct's `obfuscate`.
    version_major: u16,
}

/// One field marked, the rest as before; a default is obfuscated too.
#[frus_macros::env]
struct Marked {
    #[obfuscate]
    #[default("https://hidden-default.example")]
    api_url: &'static str,
    #[obfuscate]
    #[key("FRUS_TEST_ENV_NEVER_SET")]
    token: Option<String>,
    #[default("plain")]
    label: &'static str,
}

#[test]
fn obfuscated_values_read_back_as_given() {
    let hidden = Hidden::get();
    assert_eq!(hidden.name, env!("CARGO_PKG_NAME"));
    assert_eq!(hidden.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(hidden.description, Some(env!("CARGO_PKG_DESCRIPTION")));
    assert_eq!(Hidden::VERSION_MAJOR, hidden.version_major);

    let marked = Marked::get();
    assert_eq!(marked.api_url, "https://hidden-default.example");
    assert_eq!(marked.token, None);
    assert_eq!(Marked::LABEL, marked.label);
}

#[test]
fn what_does_not_read_does_not_compile() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/env_ui/*.rs");
}
