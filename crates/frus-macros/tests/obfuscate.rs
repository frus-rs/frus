// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `obfuscated!` and `#[obfuscate_strings]` end to end: the generated code is std-only, so these
//! tests exercise the real expansion (and the real runtime decode) without the rest of frus.
//!
//! `plain!`, the opt-out, lives in the `frus`/`frus-widgets` facades; here a one-line copy stands
//! in for it so the attribute's macro-skip has something real to leave alone.

/// The opt-out marker, as the facades define it.
macro_rules! plain {
    ($literal:literal) => {
        $literal
    };
}

#[test]
fn a_literal_round_trips_to_itself() {
    let endpoint = frus_macros::obfuscated!("https://api.example.com/v1/users");
    assert_eq!(endpoint, "https://api.example.com/v1/users");
}

#[test]
fn escapes_unicode_and_raw_strings_survive() {
    assert_eq!(
        frus_macros::obfuscated!("tab\tnewline\nquote\"backslash\\"),
        "tab\tnewline\nquote\"backslash\\"
    );
    assert_eq!(
        frus_macros::obfuscated!("café — déjà vu \u{1F680}"),
        "café — déjà vu \u{1F680}"
    );
    assert_eq!(
        frus_macros::obfuscated!(r"C:\Users\dev\secret.txt"),
        r"C:\Users\dev\secret.txt"
    );
    assert_eq!(
        frus_macros::obfuscated!(r#"{"url":"https://x.example"}"#),
        r#"{"url":"https://x.example"}"#
    );
    assert_eq!(frus_macros::obfuscated!(""), "");
}

#[test]
fn the_value_is_a_static_str() {
    // It must be usable where a `&'static str` is required.
    fn needs_static(_: &'static str) {}
    needs_static(frus_macros::obfuscated!("still static"));
    let owned: String = frus_macros::obfuscated!("to owned").to_owned();
    assert_eq!(owned, "to owned");
}

#[frus_macros::obfuscate_strings]
mod endpoints {
    pub fn base() -> &'static str {
        "https://api.example.com"
    }

    pub fn path() -> &'static str {
        "/v2/orders"
    }

    // A format template stays a literal (the attribute does not reach into a macro body), so this
    // still compiles and runs.
    pub fn greeting(name: &str) -> String {
        format!("hello {name} from {}", "the server")
    }

    // Kept visible on purpose through the opt-out.
    pub fn scheme() -> &'static str {
        plain!("https")
    }

    // A constant is left as a plain literal (a runtime value is not a constant).
    pub const VERSION: &str = "1.0.0";

    // An attribute's contents are untouched.
    #[allow(dead_code)]
    pub fn flagged() -> &'static str {
        "flag"
    }
}

#[test]
fn the_attribute_rewrites_a_whole_module() {
    assert_eq!(endpoints::base(), "https://api.example.com");
    assert_eq!(endpoints::path(), "/v2/orders");
    assert_eq!(endpoints::greeting("ada"), "hello ada from the server");
    assert_eq!(endpoints::scheme(), "https");
    assert_eq!(endpoints::VERSION, "1.0.0");
    assert_eq!(endpoints::flagged(), "flag");
}

#[frus_macros::obfuscate_strings]
fn in_a_function() -> Vec<&'static str> {
    // Literals in ordinary expression positions, including inside a match expression's arms and a
    // closure, are rewritten; the `vec!` body is a macro and is left alone.
    let direct = "alpha";
    let closure = || "beta";
    let from_closure = closure();
    let mapped: &str = [1].iter().map(|_| "gamma").next().unwrap();
    vec![direct, from_closure, mapped]
}

#[test]
fn the_attribute_rewrites_a_function_body() {
    assert_eq!(in_a_function(), vec!["alpha", "beta", "gamma"]);
}
