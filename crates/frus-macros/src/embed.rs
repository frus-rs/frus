// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `embed_asset!` (milestone 968): a file of the application compiled into it, as the
//! `&'static [u8]` every widget that shows bytes takes (`Image::memory`, `SvgPicture::memory`,
//! `Lottie::memory`, `VideoPlayerController::asset`).
//!
//! - `embed_asset!("assets/logo.png")` is `include_bytes!` with the path taken from the crate's
//!   root (the directory of its `Cargo.toml`), as an asset is named everywhere else, rather than
//!   from the file the macro is written in.
//! - `embed_asset!("assets/intro.mp4", obfuscate)` reads the file while the crate compiles and
//!   writes it encrypted, with `obfuscated!`'s per-build keystream; it is decrypted the first time
//!   it is asked for and kept, so `strings`, `binwalk` or a search for a PNG header in the shipped
//!   binary finds nothing. Obfuscation, not secrecy: the key is in the binary too.
//!
//! Either way cargo builds again when the file changes: the obfuscated form names the file with
//! `include_bytes!` in a constant nothing uses, which the compiler tracks and does not keep.

use std::path::{Path, PathBuf};

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::{LitStr, Token};

/// `"path"` or `"path", obfuscate`.
struct Args {
    path: LitStr,
    obfuscate: bool,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let path: LitStr = input.parse()?;
        let mut obfuscate = false;
        if input.parse::<Option<Token![,]>>()?.is_some() && !input.is_empty() {
            let word: syn::Ident = input.parse()?;
            if word != "obfuscate" {
                return Err(syn::Error::new(
                    word.span(),
                    "embed_asset! takes a path, then `obfuscate` or nothing",
                ));
            }
            obfuscate = true;
            input.parse::<Option<Token![,]>>()?;
        }
        if !input.is_empty() {
            return Err(input.error("embed_asset! takes a path, then `obfuscate` or nothing"));
        }
        Ok(Args { path, obfuscate })
    }
}

pub fn embed_asset(input: TokenStream) -> TokenStream {
    match expand(input) {
        Ok(tokens) => tokens,
        Err(error) => error.to_compile_error(),
    }
}

/// Where `written` is: as it is when absolute, else from the crate's root.
fn resolve(written: &str, root: Option<&Path>) -> PathBuf {
    let path = Path::new(written);
    match root {
        Some(root) if path.is_relative() => root.join(path),
        _ => path.to_path_buf(),
    }
}

fn expand(input: TokenStream) -> syn::Result<TokenStream> {
    let args: Args = syn::parse2(input)?;
    let root = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let path = resolve(&args.path.value(), root.as_deref());
    let shown = path.display().to_string();
    let literal = LitStr::new(&shown, Span::call_site());
    if !path.is_file() {
        return Err(syn::Error::new(
            args.path.span(),
            format!(
                "embed_asset!: there is no file {shown} (a path is taken from the directory of \
                 the crate's Cargo.toml)"
            ),
        ));
    }
    if !args.obfuscate {
        return Ok(quote! {
            {
                const BYTES: &[u8] = ::core::include_bytes!(#literal);
                BYTES
            }
        });
    }
    let bytes = std::fs::read(&path).map_err(|error| {
        syn::Error::new(args.path.span(), format!("embed_asset!: {shown}: {error}"))
    })?;
    let tracked = quote! {
        const _: &[u8] = ::core::include_bytes!(#literal);
    };
    Ok(crate::obfuscate::reveal_bytes_block(&bytes, tracked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_taken_from_the_crate_s_root() {
        let root = Path::new("/work/app");
        assert_eq!(
            resolve("assets/logo.png", Some(root)),
            root.join("assets/logo.png")
        );
        let absolute = std::env::temp_dir().join("x.png");
        assert_eq!(resolve(absolute.to_str().unwrap(), Some(root)), absolute);
        assert_eq!(resolve("a.png", None), Path::new("a.png"));
    }

    #[test]
    fn the_obfuscated_form_carries_no_plain_bytes() {
        // This crate's own manifest: a file that is there, with a known line in it.
        let plain = quote! { "Cargo.toml" };
        let out = embed_asset(plain).to_string();
        assert!(out.contains("include_bytes"), "{out}");

        let out = embed_asset(quote! { "Cargo.toml", obfuscate }).to_string();
        assert!(out.contains("include_bytes"), "tracked for cargo: {out}");
        assert!(out.contains("frus_reveal"));
        assert!(
            !out.contains("proc-macro"),
            "the manifest's text is not in the expansion"
        );

        let error = embed_asset(quote! { "no/such/file.png" }).to_string();
        assert!(error.contains("there is no file"), "{error}");
        let error = embed_asset(quote! { "Cargo.toml", hide }).to_string();
        assert!(error.contains("`obfuscate` or nothing"), "{error}");
    }
}
