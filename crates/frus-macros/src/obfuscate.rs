// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Passive-inspection hardening (milestone 876): `obfuscated!` and `#[obfuscate_strings]`.
//!
//! A release binary carries every string literal in plain bytes, so `strings`, `grep` or
//! unzipping the package reveals the application's URLs, links and paths at a glance. These two
//! macros encrypt the bytes of a literal at compile time and decrypt them once, the first time
//! they are used, so a passive look at the shipped binary shows only random bytes.
//!
//! This is **obfuscation, not secrecy**: the application has to decrypt a string to use it, so
//! the key travels in the binary. It defeats `strings`, `grep`, automated scanners and a casual
//! look; it does **not** hide a value from a debugger, from the device's memory, or from a proxy
//! watching the connection. A real secret belongs on a server, never in the application.
//!
//! The generated code is self-contained: it names only `::std`, so it holds on every platform
//! and needs no runtime crate. The decryption is a short XOR keystream (a splitmix64 generator),
//! run once behind a `OnceLock`; after the first use the value is a plain `&'static str`.

use proc_macro2::{Literal, TokenStream};
use quote::{quote, ToTokens};
use syn::visit_mut::{self, VisitMut};
use syn::{Expr, ExprLit, Item, Lit};

/// The golden-ratio odd constant splitmix64 adds to its state each step. The generated code
/// repeats it verbatim, so the two keystreams — the compile-time one that encrypts and the
/// runtime one that decrypts — stay in step.
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

/// One step of the splitmix64 generator: advance the state and return the mixed output.
fn splitmix_next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(GOLDEN);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// XOR each byte with the next byte of the keystream the seed drives. XOR is its own inverse, so
/// this one function both encrypts (at compile time) and describes what the generated code does
/// at runtime.
fn xor_stream(bytes: &[u8], seed: u64) -> Vec<u8> {
    let mut state = seed;
    bytes
        .iter()
        .map(|&byte| byte ^ (splitmix_next(&mut state) as u8))
        .collect()
}

/// FNV-1a over some bytes, 64 bits. Stable across Rust versions and platforms (unlike
/// `DefaultHasher`), which matters so a pinned seed gives the same output everywhere.
fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A seed with no repeatable pattern: the wall clock, the process, a counter that climbs with
/// every literal in this compile, and the address of a stack slot (address-space layout
/// randomisation). None of it is cryptographic; it only has to differ from build to build and
/// from one literal to the next.
fn fresh_entropy() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = u64::from(std::process::id());
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let slot = 0u8;
    let address = std::ptr::addr_of!(slot) as u64;
    time ^ pid.rotate_left(17) ^ count.rotate_left(33) ^ address.rotate_left(41)
}

/// The seed for one literal.
///
/// With `FRUS_OBFUSCATION_SEED` set the seed is derived only from that value and the literal's
/// own bytes, so the build is reproducible: the same source and the same seed give the same
/// output everywhere, in any order. Without it the seed is fresh entropy per literal, so two
/// builds never share their obfuscation and the same string in two places looks different.
fn seed_for(plaintext: &[u8]) -> u64 {
    match std::env::var("FRUS_OBFUSCATION_SEED") {
        Ok(pinned) if !pinned.is_empty() => pinned_seed(&pinned, plaintext),
        _ => {
            let mut state = fresh_entropy();
            splitmix_next(&mut state)
        }
    }
}

/// The seed a pinned build derives for one literal: from the seed value and the literal's own
/// bytes only, so it is the same everywhere and in any order (a reproducible build).
fn pinned_seed(pin: &str, plaintext: &[u8]) -> u64 {
    let mut state = fnv1a(pin.as_bytes()) ^ fnv1a(plaintext);
    splitmix_next(&mut state)
}

/// The block a literal becomes: it decrypts once behind a `OnceLock` and evaluates to a
/// `&'static str`.
///
/// The seed is split into four 16-bit parts that are combined at runtime, so the binary holds no
/// single 64-bit constant equal to the key. The whole decode — the cell, its init, the key and
/// the loop — lives inside one function carrying `#[allow]`, so whatever lints the surrounding
/// crate turns on (even its own `-D clippy::…`) can never fire on this generated code.
///
/// Both the key and the cipher are passed through `black_box` before the loop. Without that, the
/// optimiser — the cipher and the key are both compile-time constants — evaluates the whole
/// decode at compile time and writes the **plaintext** back into the binary as a constant, which
/// is exactly what this is meant to prevent (seen with fat LTO on a native release; the `.wasm`
/// did not fold it, but must not be relied on to). `black_box` makes the two opaque to the
/// optimiser, so the plaintext is only ever computed at runtime.
pub(crate) fn reveal_block(value: &str) -> TokenStream {
    let decode = decode(value.as_bytes());
    quote! {
        {
            #[allow(clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction)]
            fn frus_reveal() -> &'static str {
                static CELL: ::std::sync::OnceLock<::std::string::String> =
                    ::std::sync::OnceLock::new();
                CELL.get_or_init(|| {
                    let plain: ::std::vec::Vec<u8> = #decode;
                    ::std::string::String::from_utf8(plain).unwrap_or_default()
                })
                .as_str()
            }
            frus_reveal()
        }
    }
}

/// The same for bytes (milestone 968, `embed_asset!`): a block that decrypts once and evaluates
/// to a `&'static [u8]`. `tracked` is put in front of it: what makes cargo build again when the
/// source changes, and nothing the binary keeps.
pub(crate) fn reveal_bytes_block(plaintext: &[u8], tracked: TokenStream) -> TokenStream {
    let decode = decode(plaintext);
    quote! {
        {
            #tracked
            #[allow(clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction)]
            fn frus_reveal() -> &'static [u8] {
                static CELL: ::std::sync::OnceLock<::std::vec::Vec<u8>> =
                    ::std::sync::OnceLock::new();
                CELL.get_or_init(|| #decode).as_slice()
            }
            frus_reveal()
        }
    }
}

/// An expression that decrypts `plaintext`'s cipher into a `Vec<u8>` at run time: the cipher as a
/// byte string, the key in four parts, both through `black_box` (see [`reveal_block`]).
fn decode(plaintext: &[u8]) -> TokenStream {
    let seed = seed_for(plaintext);
    let cipher = Literal::byte_string(&xor_stream(plaintext, seed));

    let part0 = Literal::u64_suffixed(seed & 0xffff);
    let part1 = Literal::u64_suffixed((seed >> 16) & 0xffff);
    let part2 = Literal::u64_suffixed((seed >> 32) & 0xffff);
    let part3 = Literal::u64_suffixed((seed >> 48) & 0xffff);

    quote! {
        {
            const CIPHER: &[u8] = #cipher;
            let part0: u64 = #part0;
            let part1: u64 = #part1;
            let part2: u64 = #part2;
            let part3: u64 = #part3;
            // `black_box` on both the key and the cipher stops the optimiser from evaluating the
            // decode at compile time and baking the plaintext back into the binary.
            let seed: u64 =
                ::std::hint::black_box(part0 | (part1 << 16) | (part2 << 32) | (part3 << 48));
            let cipher: &[u8] = ::std::hint::black_box(CIPHER);
            let mut state: u64 = seed;
            cipher
                .iter()
                .map(|&byte| {
                    state = state.wrapping_add(0x9E37_79B9_7F4A_7C15_u64);
                    let mut z: u64 = state;
                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9_u64);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB_u64);
                    z ^= z >> 31;
                    byte ^ (z as u8)
                })
                .collect::<::std::vec::Vec<u8>>()
        }
    }
}

/// `obfuscated!("literal")`: the one string literal, encrypted, as a `&'static str`.
pub fn obfuscated(input: TokenStream) -> TokenStream {
    match syn::parse2::<syn::LitStr>(input) {
        Ok(literal) => reveal_block(&literal.value()),
        Err(_) => quote! {
            ::core::compile_error!(
                "obfuscated! takes one string literal: obfuscated!(\"https://example.com\")"
            )
        },
    }
}

/// `#[obfuscate_strings]`: obfuscate every string literal in an EXPRESSION position of the item.
///
/// The work is done on the parsed syntax tree, not the raw tokens, so each literal is judged by
/// where it actually sits. A string literal is replaced only when it is an expression; everything
/// else is left exactly as written:
///
/// - a literal in a **pattern** (`match`, `if let`, `while let`) stays — a decoded block is not a
///   pattern, and rewriting it would not compile;
/// - a `const`/`static` initializer, a `const` block, a `const fn` body and a const generic's
///   default are compile-time positions — a value decoded at runtime cannot live there, so their
///   literals stay plain;
/// - a **type** (an array length, a const generic) never holds a runtime string, so it is left
///   untouched;
/// - the body of any **macro** (`println!`, `format!`, `vec!`, `frus::plain!`, a macro of your
///   own) is opaque to the syntax tree, so a `format!` template stays a literal and `plain!("…")`
///   keeps one visible on purpose. A literal that another macro *produces* is invisible here too.
pub fn obfuscate_strings(_attr: TokenStream, item: TokenStream) -> TokenStream {
    match syn::parse2::<Item>(item) {
        Ok(mut parsed) => {
            Obfuscator.visit_item_mut(&mut parsed);
            parsed.into_token_stream()
        }
        Err(error) => error.to_compile_error(),
    }
}

/// Rewrites string literals in expression position and leaves every other position alone.
struct Obfuscator;

impl VisitMut for Obfuscator {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        // Rewrite the children first (nested expressions), then this node if it is a bare string
        // literal. A literal in a pattern never reaches here: patterns are visited through
        // `visit_pat_mut`, which does not dispatch to `visit_expr_mut`.
        visit_mut::visit_expr_mut(self, expr);
        if let Expr::Lit(ExprLit {
            attrs,
            lit: Lit::Str(string),
        }) = expr
        {
            if attrs.is_empty() {
                if let Ok(replacement) = syn::parse2::<Expr>(reveal_block(&string.value())) {
                    *expr = replacement;
                }
            }
        }
    }

    // Compile-time positions: a value decoded at runtime cannot live in any of these, so do not
    // descend into them — their literals stay plain.
    fn visit_item_const_mut(&mut self, _: &mut syn::ItemConst) {}
    fn visit_item_static_mut(&mut self, _: &mut syn::ItemStatic) {}
    fn visit_impl_item_const_mut(&mut self, _: &mut syn::ImplItemConst) {}
    fn visit_trait_item_const_mut(&mut self, _: &mut syn::TraitItemConst) {}
    fn visit_expr_const_mut(&mut self, _: &mut syn::ExprConst) {}
    fn visit_const_param_mut(&mut self, _: &mut syn::ConstParam) {}

    fn visit_item_fn_mut(&mut self, function: &mut syn::ItemFn) {
        if function.sig.constness.is_none() {
            visit_mut::visit_item_fn_mut(self, function);
        }
    }

    fn visit_impl_item_fn_mut(&mut self, function: &mut syn::ImplItemFn) {
        if function.sig.constness.is_none() {
            visit_mut::visit_impl_item_fn_mut(self, function);
        }
    }

    fn visit_trait_item_fn_mut(&mut self, function: &mut syn::TraitItemFn) {
        if function.sig.constness.is_none() {
            visit_mut::visit_trait_item_fn_mut(self, function);
        }
    }

    // A type holds only compile-time expressions (an array length, a const generic) and never a
    // runtime string, so there is nothing to obfuscate inside one.
    fn visit_type_mut(&mut self, _: &mut syn::Type) {}

    // An attribute's value is not an expression. `///` is `#[doc = "…"]`, and `#[key = "…"]`
    // (`#[deprecated = "…"]`, a `cfg_attr`'d `doc`, your own) is a `Meta::NameValue` whose value
    // syn would otherwise hand to `visit_expr_mut` — rewriting it into `#[doc = { … }]`, which is
    // not a literal and does not compile. Never descend into an attribute.
    fn visit_attribute_mut(&mut self, _: &mut syn::Attribute) {}

    // A const generic *argument* (`Foo::<{ "x" }>`, nightly `adt_const_params`) is a compile-time
    // position; leave it. Other generic arguments (types, lifetimes) descend as usual, where
    // `visit_type_mut` then skips them.
    fn visit_generic_argument_mut(&mut self, argument: &mut syn::GenericArgument) {
        if !matches!(argument, syn::GenericArgument::Const(_)) {
            visit_mut::visit_generic_argument_mut(self, argument);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keystream_is_its_own_inverse() {
        let seed = 0x0123_4567_89ab_cdef;
        for text in [
            "https://sentinel-passive-check.example/secret-path",
            "",
            "a",
            "\u{1F600} café — déjà vu",
            "line1\nline2\ttab",
        ] {
            let cipher = xor_stream(text.as_bytes(), seed);
            let back = xor_stream(&cipher, seed);
            assert_eq!(back, text.as_bytes(), "round trip for {text:?}");
        }
    }

    #[test]
    fn the_cipher_is_not_the_plaintext() {
        let text = b"https://sentinel-passive-check.example/secret-path";
        let cipher = xor_stream(text, seed_for(text));
        assert_ne!(&cipher[..], &text[..], "cipher must differ from plaintext");
        // No six-byte run of the plaintext survives in the cipher.
        let needle = b"sentinel";
        assert!(
            !cipher.windows(needle.len()).any(|w| w == needle),
            "the host must not appear in the cipher bytes"
        );
    }

    #[test]
    fn a_pinned_seed_is_reproducible_and_a_fresh_one_is_not() {
        let text = b"https://example.com";
        // A pinned seed depends only on the pin and the literal, so it repeats exactly.
        assert_eq!(pinned_seed("pin-me", text), pinned_seed("pin-me", text));
        // A different literal, or a different pin, gives a different seed.
        assert_ne!(
            pinned_seed("pin-me", text),
            pinned_seed("pin-me", b"https://other")
        );
        assert_ne!(pinned_seed("pin-me", text), pinned_seed("other-pin", text));

        // Without a pin the seed is fresh entropy, different every call.
        assert_ne!(
            seed_for(text),
            seed_for(text),
            "a fresh seed differs each call"
        );
    }

    /// The attribute rewrites an expression-position literal but leaves a pattern literal, a
    /// `const` initializer and a type's `'static` alone, so tricky shapes compile.
    #[test]
    fn the_attribute_rewrites_only_expression_literals() {
        let input: TokenStream = quote! {
            fn probe() -> &'static str {
                const KEPT: &str = "https://kept.example";
                let _ = KEPT;
                match "classify-me" {
                    "alpha" => {}
                    _ => {}
                }
                "https://rewritten.example"
            }
        };
        let output = obfuscate_strings(TokenStream::new(), input).to_string();
        // The returned literal is gone (rewritten into the decode block).
        assert!(
            !output.contains("https://rewritten.example"),
            "an expression literal must be rewritten"
        );
        // The `const` initializer and the match-arm pattern are untouched.
        assert!(
            output.contains("https://kept.example"),
            "a const initializer must stay plain"
        );
        assert!(
            output.contains("\"alpha\""),
            "a match-arm pattern must stay plain"
        );
        // The match *scrutinee* is an expression, so it is rewritten.
        assert!(
            !output.contains("classify-me"),
            "the match scrutinee is an expression and must be rewritten"
        );
    }
}
