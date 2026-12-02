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

use proc_macro2::{Delimiter, Group, Literal, Spacing, TokenStream, TokenTree};
use quote::quote;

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
/// single 64-bit constant equal to the key. The decode itself lives in a named inner function
/// carrying `#[allow]`, so whatever lint settings the surrounding crate turns on, the generated
/// code never trips `-D warnings`.
///
/// Both the key and the cipher are passed through `black_box` before the loop. Without that, the
/// optimiser — the cipher and the key are both compile-time constants — evaluates the whole
/// decode at compile time and writes the **plaintext** back into the binary as a constant, which
/// is exactly what this is meant to prevent (seen with fat LTO on a native release; the `.wasm`
/// did not fold it, but must not be relied on to). `black_box` makes the two opaque to the
/// optimiser, so the plaintext is only ever computed at runtime.
fn reveal_block(value: &str) -> TokenStream {
    let plaintext = value.as_bytes();
    let seed = seed_for(plaintext);
    let cipher = xor_stream(plaintext, seed);
    let bytes = cipher.iter().map(|byte| Literal::u8_suffixed(*byte));

    let part0 = Literal::u64_suffixed(seed & 0xffff);
    let part1 = Literal::u64_suffixed((seed >> 16) & 0xffff);
    let part2 = Literal::u64_suffixed((seed >> 32) & 0xffff);
    let part3 = Literal::u64_suffixed((seed >> 48) & 0xffff);

    quote! {
        {
            static CELL: ::std::sync::OnceLock<::std::string::String> = ::std::sync::OnceLock::new();
            #[allow(clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction)]
            fn frus_reveal() -> ::std::string::String {
                const CIPHER: &[u8] = &[#(#bytes),*];
                let part0: u64 = #part0;
                let part1: u64 = #part1;
                let part2: u64 = #part2;
                let part3: u64 = #part3;
                // `black_box` on both the key and the cipher stops the optimiser from evaluating
                // the decode at compile time and baking the plaintext back into the binary.
                let seed: u64 =
                    ::std::hint::black_box(part0 | (part1 << 16) | (part2 << 32) | (part3 << 48));
                let cipher: &[u8] = ::std::hint::black_box(CIPHER);
                let mut state: u64 = seed;
                let plain: ::std::vec::Vec<u8> = cipher
                    .iter()
                    .map(|&byte| {
                        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15_u64);
                        let mut z: u64 = state;
                        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9_u64);
                        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB_u64);
                        z ^= z >> 31;
                        byte ^ (z as u8)
                    })
                    .collect();
                ::std::string::String::from_utf8(plain).unwrap_or_default()
            }
            CELL.get_or_init(frus_reveal).as_str()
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

/// `#[obfuscate_strings]`: rewrite every string literal in the item through `obfuscated!`.
pub fn obfuscate_strings(_attr: TokenStream, item: TokenStream) -> TokenStream {
    rewrite(item)
}

/// The value of a string literal token (`"…"`, `r"…"`, `r#"…"#`, with its escapes and unicode
/// resolved), or `None` for a byte string, a char, a number — anything that is not a plain
/// string.
fn string_literal_value(literal: &Literal) -> Option<String> {
    match syn::Lit::new(literal.clone()) {
        syn::Lit::Str(string) => Some(string.value()),
        _ => None,
    }
}

/// Walk a token stream and obfuscate the string literals in it, leaving alone the places a
/// runtime value cannot go or a literal is not really text:
///
/// - attributes (`#[…]`, `#![…]`) — their contents are not expressions;
/// - the body of any nested macro invocation (`println!`, `format!`, `vec!`, `plain!`, a macro of
///   your own) — its grammar is the macro's, not ours, so a format string stays a literal and
///   `plain!("…")` keeps one visible on purpose;
/// - a `const` or `static` initializer, and a `const` block or `const fn` body — a value decoded
///   at runtime is not a constant.
fn rewrite(stream: TokenStream) -> TokenStream {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            // An attribute: `#` then an optional `!` then a `[…]` group, all left untouched.
            TokenTree::Punct(punct) if punct.as_char() == '#' => {
                out.push(tokens[i].clone());
                i += 1;
                if let Some(TokenTree::Punct(bang)) = tokens.get(i) {
                    if bang.as_char() == '!' {
                        out.push(tokens[i].clone());
                        i += 1;
                    }
                }
                if let Some(TokenTree::Group(group)) = tokens.get(i) {
                    if group.delimiter() == Delimiter::Bracket {
                        out.push(tokens[i].clone());
                        i += 1;
                    }
                }
            }
            // `const` / `static`: pass everything through, unchanged, up to and including the
            // first `;` or brace group at this level — the end of the item or of its body.
            TokenTree::Ident(ident) if *ident == "const" || *ident == "static" => {
                out.push(tokens[i].clone());
                i += 1;
                while i < tokens.len() {
                    let token = tokens[i].clone();
                    let stop = matches!(&token, TokenTree::Punct(p) if p.as_char() == ';')
                        || matches!(&token, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
                    out.push(token);
                    i += 1;
                    if stop {
                        break;
                    }
                }
            }
            // A macro invocation `name ! group`: the name and `!` and the whole body, untouched.
            TokenTree::Ident(_)
                if matches!(tokens.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '!' && p.spacing() == Spacing::Alone)
                    && matches!(tokens.get(i + 2), Some(TokenTree::Group(_))) =>
            {
                out.push(tokens[i].clone());
                out.push(tokens[i + 1].clone());
                out.push(tokens[i + 2].clone());
                i += 3;
            }
            // Any other group: rewrite what is inside it.
            TokenTree::Group(group) => {
                let mut rewritten = Group::new(group.delimiter(), rewrite(group.stream()));
                rewritten.set_span(group.span());
                out.push(TokenTree::Group(rewritten));
                i += 1;
            }
            // A string literal in an ordinary position: obfuscate it.
            TokenTree::Literal(literal) => {
                match string_literal_value(literal) {
                    Some(value) => out.extend(reveal_block(&value)),
                    None => out.push(tokens[i].clone()),
                }
                i += 1;
            }
            _ => {
                out.push(tokens[i].clone());
                i += 1;
            }
        }
    }
    out.into_iter().collect()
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

    #[test]
    fn a_string_literal_is_recognised_and_other_literals_are_not() {
        let string: Literal = Literal::string("hello");
        assert_eq!(string_literal_value(&string).as_deref(), Some("hello"));
        let number: Literal = Literal::u32_suffixed(42);
        assert_eq!(string_literal_value(&number), None);
        let byte: Literal = Literal::byte_string(b"bytes");
        assert_eq!(string_literal_value(&byte), None);
    }
}
