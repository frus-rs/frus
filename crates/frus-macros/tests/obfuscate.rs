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

// Shapes that a token-level walker mistook for a `const`/`static` item and silently passed
// through unchanged (leaking the plaintext): `'static` in a return type or a bound, and a
// `const` generic. On the syntax tree they are a lifetime, a bound and a generic parameter — not
// items — so the body literals are obfuscated and the values stay correct.
#[frus_macros::obfuscate_strings]
mod tricky {
    pub fn returns_static() -> &'static str {
        let local: &'static str = "https://returns-static.example";
        local
    }

    pub fn bound<T>(_value: &T) -> String
    where
        T: 'static,
    {
        "https://where-static.example".to_string()
    }

    pub fn const_generic<const N: usize>() -> &'static str {
        let _ = N;
        "https://const-generic.example"
    }
}

#[test]
fn tricky_static_and_const_generic_shapes_compile_and_obfuscate() {
    assert_eq!(tricky::returns_static(), "https://returns-static.example");
    assert_eq!(tricky::bound(&0_u8), "https://where-static.example");
    assert_eq!(
        tricky::const_generic::<1>(),
        "https://const-generic.example"
    );
}

// String literals in `match` / `if let` patterns must stay patterns (rewriting one into a
// decode block does not compile); the scrutinee and the arm bodies are expressions and are
// obfuscated.
#[frus_macros::obfuscate_strings]
fn classify(input: &str) -> &'static str {
    match input {
        "alpha" => "https://matched-alpha.example",
        other => {
            if let "beta" = other {
                "https://matched-beta.example"
            } else {
                "https://matched-none.example"
            }
        }
    }
}

#[test]
fn literals_in_patterns_compile_and_the_arms_obfuscate() {
    assert_eq!(classify("alpha"), "https://matched-alpha.example");
    assert_eq!(classify("beta"), "https://matched-beta.example");
    assert_eq!(classify("zeta"), "https://matched-none.example");
}

// A `///` doc comment is `#[doc = "…"]`, and `#[deprecated = "…"]` is a `#[key = "…"]`
// attribute: the attribute value is a literal, not an expression, so the attribute must be left
// untouched or it is rewritten into `#[doc = { … }]`, which does not compile. The body literals
// are still obfuscated.
#[frus_macros::obfuscate_strings]
mod documented {
    /// A documented accessor — the doc comment expands to `#[doc = "..."]`.
    pub fn described() -> &'static str {
        "https://documented-fn.example"
    }

    #[deprecated = "use described"]
    pub fn legacy() -> &'static str {
        "https://deprecated-fn.example"
    }
}

#[test]
fn documented_and_attributed_items_compile_and_obfuscate() {
    assert_eq!(documented::described(), "https://documented-fn.example");
    #[allow(deprecated)]
    let legacy = documented::legacy();
    assert_eq!(legacy, "https://deprecated-fn.example");
}
