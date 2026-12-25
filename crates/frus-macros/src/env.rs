// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `#[frus::env]` (milestone 964): a struct whose fields are the build's defines, typed.
//!
//! Each field is read from `FRUS_DEFINE_<KEY>` (the key is the field's name in capitals, or
//! `#[key("…")]`), the variable `frus run --define KEY=VALUE`, a flavor's `defines` and
//! `--define-from-file` set. The generated code reads it with `option_env!`, so cargo builds
//! again when it changes, and checks it in a `const` item, so a key that is missing or does not
//! parse stops the build with a message that names it.
//!
//! What is generated, for `struct Env { api_url: &'static str, retries: u16 }`:
//!
//! - the struct, its helper attributes taken off;
//! - for each field a `const _: () = …;` that panics, at compile time, when the key is missing
//!   (and has no `#[default("…")]`) or its value is not one of the field's type;
//! - for each field whose type can be one, an associated constant named by its key
//!   (`Env::API_URL`, `Env::RETRIES`);
//! - `Env::get()`, the whole struct, made once.
//!
//! A text field marked `#[obfuscate]` (or every one, with `#[frus::env(obfuscate)]`; milestone
//! 967) is read by the macro itself and written as encrypted bytes that decrypt on first access,
//! with `obfuscated!`'s keystream; it is no constant, since a constant is plain bytes wherever it
//! is used. Obfuscation, not secrecy: the key is in the binary too.
//!
//! The parsing is a handful of `const fn`s in a hidden module beside the struct, used by the
//! checks and the values alike, so what compiles is what reads.

use std::path::Path;

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Fields, GenericArgument, ItemStruct, LitStr, PathArguments, Token, Type};

/// The variable a key is read from, unless the struct says otherwise.
const PREFIX: &str = "FRUS_DEFINE_";

/// The variable frus sets in every build it starts, beside the defines: a build without it is
/// one cargo started on its own (an editor's test button, rust-analyzer), and `#[frus::env]`
/// then reads the `.env` files itself (milestone 1013).
const BY_FRUS: &str = "FRUS_DEFINES";

/// The variables a flavor's values are read from, in a build that holds every flavor's
/// (milestone 1013): `FRUS_FLAVOR_3_dev_DEFINE_<KEY>`. The name's length keeps two flavors'
/// variables apart whatever their names hold.
pub(crate) fn flavor_prefix(flavor: &str) -> String {
    format!("FRUS_FLAVOR_{}_{flavor}_DEFINE_", flavor.len())
}

/// What frus sets when it gives a flavor's values: [`flavor_prefix`] with `DEFINES` for
/// `DEFINE_`, a name no key's variable can have.
pub(crate) fn flavor_marker(flavor: &str) -> String {
    format!("FRUS_FLAVOR_{}_{flavor}_DEFINES", flavor.len())
}

/// `#[frus::env]`, `#[frus::env(prefix = "…")]`, `#[frus::env(flavor = "…")]`,
/// `#[frus::env(obfuscate)]`.
struct Args {
    /// `prefix = "…"`: variables of the struct's own, which frus does not set.
    prefix: Option<String>,
    /// `flavor = "…"` (milestone 1013): the values of that flavor, whichever the build is.
    flavor: Option<String>,
    /// `obfuscate` or `obfuscate = true` (milestone 967): every text field is obfuscated.
    obfuscate: bool,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut prefix = None;
        let mut flavor = None;
        let mut obfuscate = false;
        while !input.is_empty() {
            let name: syn::Ident = input.parse()?;
            if name == "prefix" {
                input.parse::<Token![=]>()?;
                prefix = Some(input.parse::<LitStr>()?.value());
            } else if name == "flavor" {
                input.parse::<Token![=]>()?;
                let lit = input.parse::<LitStr>()?;
                let value = lit.value();
                if value.is_empty()
                    || !value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err(syn::Error::new(
                        lit.span(),
                        "a flavor's name is letters, digits, `_` and `-`",
                    ));
                }
                flavor = Some(value);
            } else if name == "obfuscate" {
                obfuscate = if input.peek(Token![=]) {
                    input.parse::<Token![=]>()?;
                    input.parse::<syn::LitBool>()?.value
                } else {
                    true
                };
            } else {
                return Err(syn::Error::new(
                    name.span(),
                    "frus::env takes `prefix = \"…\"`, `flavor = \"…\"` and `obfuscate`",
                ));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        if prefix.is_some() && flavor.is_some() {
            return Err(input.error(
                "frus::env takes `prefix` or `flavor`, not both: a flavor's variables are frus's",
            ));
        }
        Ok(Args {
            prefix,
            flavor,
            obfuscate,
        })
    }
}

/// Where a struct's values come from.
struct Source {
    /// The variables' prefix: `FRUS_DEFINE_`, a flavor's, or the struct's own.
    prefix: String,
    /// `flavor = "…"`.
    flavor: Option<String>,
    /// The variable whose presence says frus gave the values; `None` for a prefix of the
    /// struct's own.
    marker: Option<String>,
    /// The `.env` files read when frus did not give the values; `None` when it did, or for a
    /// prefix of the struct's own.
    files: Option<Files>,
}

/// The project's `.env` files, read by the macro (milestone 1013).
struct Files {
    /// Every value, a later file's winning.
    values: Vec<(String, String)>,
    /// The files read, as paths for `include_bytes!` (so cargo builds again when one changes)
    /// and as names for the messages.
    read: Vec<(std::path::PathBuf, String)>,
    /// The flavor whose file was looked for, if any.
    flavor: Option<String>,
}

impl Source {
    fn new(args: &Args) -> syn::Result<Source> {
        if let Some(prefix) = &args.prefix {
            return Ok(Source {
                prefix: prefix.clone(),
                flavor: None,
                marker: None,
                files: None,
            });
        }
        let (prefix, marker) = match &args.flavor {
            Some(flavor) => (flavor_prefix(flavor), flavor_marker(flavor)),
            None => (PREFIX.to_string(), BY_FRUS.to_string()),
        };
        let files = if std::env::var_os(&marker).is_some() {
            None
        } else {
            let flavor = args
                .flavor
                .clone()
                .or_else(|| std::env::var("FRUS_FLAVOR").ok().filter(|f| !f.is_empty()));
            let root = application_root().map_err(|e| syn::Error::new(Span::call_site(), e))?;
            Some(read_files(&root, flavor).map_err(|e| syn::Error::new(Span::call_site(), e))?)
        };
        Ok(Source {
            prefix,
            flavor: args.flavor.clone(),
            marker: Some(marker),
            files,
        })
    }

    /// The value the files give `key`, when the macro read them.
    fn file_value(&self, key: &str) -> Option<String> {
        let files = self.files.as_ref()?;
        files
            .values
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    /// What makes cargo build the struct again: the marker and the flavor, read with
    /// `option_env!`, and the files read, with `include_bytes!`. Evaluated at compile time, they
    /// leave no byte in the binary.
    fn tracking(&self) -> TokenStream {
        let Some(marker) = &self.marker else {
            return TokenStream::new();
        };
        let mut tokens = quote! {
            const _: ::core::option::Option<&str> = ::core::option_env!(#marker);
        };
        if self.flavor.is_none() {
            tokens.extend(quote! {
                const _: ::core::option::Option<&str> = ::core::option_env!("FRUS_FLAVOR");
            });
        }
        for (path, _) in self.files.iter().flat_map(|f| &f.read) {
            let path = path.to_string_lossy();
            tokens.extend(quote! { const _: &[u8] = ::core::include_bytes!(#path); });
        }
        tokens
    }
}

/// The folder of the application whose `.env` files the struct reads: the crate's own, or for
/// the crate `frus env build` writes (`packages/env`, its manifest marked), the application's
/// two folders up.
fn application_root() -> Result<std::path::PathBuf, String> {
    let dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(std::path::PathBuf::from)
        .ok_or("frus::env: CARGO_MANIFEST_DIR is not set: build with cargo or frus")?;
    let generated = std::fs::read_to_string(dir.join("Cargo.toml")).is_ok_and(|manifest| {
        manifest
            .lines()
            .any(|line| line.trim() == "[package.metadata.frus.env]")
    });
    Ok(match (generated, dir.parent().and_then(Path::parent)) {
        (true, Some(root)) => root.to_path_buf(),
        _ => dir,
    })
}

/// Reads `.env`, then the flavor's file, as frus reads them (the same `dotenv.rs`). Only plain
/// files: an encrypted one, and a flavor's `defines` table, are frus's to read.
fn read_files(root: &Path, flavor: Option<String>) -> Result<Files, String> {
    let mut values: Vec<(String, String)> = Vec::new();
    let mut read = Vec::new();
    let mut slots = vec![vec![".env".to_string()]];
    if let Some(flavor) = &flavor {
        slots.push(
            crate::dotenv::flavor_spellings(flavor)
                .into_iter()
                .map(|name| format!(".env.{name}"))
                .collect(),
        );
    }
    for names in slots {
        let present: Vec<&String> = names.iter().filter(|n| root.join(n).is_file()).collect();
        if present.len() > 1 {
            return Err(format!(
                "frus::env: {} are both there, and a flavor reads one file: keep one",
                present
                    .iter()
                    .map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join(" and ")
            ));
        }
        let Some(name) = present.first() else {
            continue;
        };
        let path = root.join(name);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("frus::env: {}: {e}", path.display()))?;
        let pairs = crate::dotenv::defines_from_env_after(&text, &values)
            .map_err(|e| format!("frus::env: {name}: {e}"))?;
        for (key, value) in pairs {
            values.retain(|(k, _)| *k != key);
            values.push((key, value));
        }
        read.push((path, name.to_string()));
    }
    Ok(Files {
        values,
        read,
        flavor,
    })
}

/// What a field holds, as far as reading it goes.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// `&'static str`.
    Str,
    /// `String`.
    Owned,
    Bool,
    /// An integer type, by name.
    Int(&'static str),
    /// `f32` or `f64`.
    Float(&'static str),
}

const INTS: [&str; 10] = [
    "u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64", "isize",
];

impl Kind {
    /// Whether the value can be an associated constant.
    fn constant(self) -> bool {
        !matches!(self, Kind::Owned | Kind::Float(_))
    }

    /// Whether the value is text, the one kind obfuscation hides: `strings` and `grep` find
    /// text, not the bytes of a number.
    fn text(self) -> bool {
        matches!(self, Kind::Str | Kind::Owned)
    }

    /// What the field holds, in the words of an error.
    fn wants(self) -> String {
        match self {
            Kind::Str | Kind::Owned => "a string".to_string(),
            Kind::Bool => "`true`, `false`, `1` or `0`".to_string(),
            Kind::Int(name) => format!("a whole number that fits a `{name}`"),
            Kind::Float(name) => format!("a number (`{name}`)"),
        }
    }
}

/// One field, read.
struct Field {
    ident: syn::Ident,
    ty: Type,
    kind: Kind,
    optional: bool,
    key: String,
    default: Option<LitStr>,
    vis: syn::Visibility,
    /// Stored encrypted, decrypted on first access (milestone 967).
    obfuscate: bool,
    /// The value the `.env` files give it, read by the macro in a build cargo started on its
    /// own (milestone 1013); the variable, when set, wins.
    fallback: Option<String>,
}

impl Field {
    /// Whether the field is an associated constant: one that is obfuscated is not, since a
    /// constant is written out as plain bytes wherever it is used, and neither is one whose key
    /// is no constant's name (milestone 1012: `#[key("apiUrl")]`).
    fn constant(&self) -> bool {
        self.kind.constant() && !self.obfuscate && constant_name(&self.key)
    }
}

/// Whether a key names a constant: capitals, digits and `_`, a capital among them.
fn constant_name(key: &str) -> bool {
    key.bytes().any(|b| b.is_ascii_uppercase())
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The kind of a type the macro reads, and whether it was an `Option` of it.
fn kind_of(ty: &Type) -> Option<(Kind, bool)> {
    if let Type::Path(path) = ty {
        let last = path.path.segments.last()?;
        if last.ident == "Option" {
            if let PathArguments::AngleBracketed(args) = &last.arguments {
                if let Some(GenericArgument::Type(inner)) = args.args.first() {
                    let (kind, optional) = kind_of(inner)?;
                    return (!optional).then_some((kind, true));
                }
            }
            return None;
        }
        if !last.arguments.is_empty() || path.qself.is_some() {
            return None;
        }
        let name = last.ident.to_string();
        return match name.as_str() {
            "String" => Some((Kind::Owned, false)),
            "bool" => Some((Kind::Bool, false)),
            "f32" => Some((Kind::Float("f32"), false)),
            "f64" => Some((Kind::Float("f64"), false)),
            _ => INTS
                .iter()
                .find(|int| **int == name)
                .map(|int| (Kind::Int(int), false)),
        };
    }
    if let Type::Reference(reference) = ty {
        let is_static = reference
            .lifetime
            .as_ref()
            .is_some_and(|l| l.ident == "static");
        if is_static && reference.mutability.is_none() {
            if let Type::Path(path) = reference.elem.as_ref() {
                if path.path.is_ident("str") {
                    return Some((Kind::Str, false));
                }
            }
        }
    }
    None
}

/// Takes `#[name("…")]` off a field and answers its string.
fn take(attrs: &mut Vec<Attribute>, name: &str) -> syn::Result<Option<LitStr>> {
    let mut found = None;
    let mut error = None;
    attrs.retain(|attr| {
        if !attr.path().is_ident(name) {
            return true;
        }
        match attr.parse_args::<LitStr>() {
            Ok(value) => found = Some(value),
            Err(_) => {
                error = Some(syn::Error::new(
                    attr.span(),
                    format!("write it `#[{name}(\"…\")]`"),
                ))
            }
        }
        false
    });
    match error {
        Some(error) => Err(error),
        None => Ok(found),
    }
}

/// Takes a bare `#[name]` off a field and answers whether it was there.
fn take_flag(attrs: &mut Vec<Attribute>, name: &str) -> syn::Result<bool> {
    let mut found = false;
    let mut error = None;
    attrs.retain(|attr| {
        if !attr.path().is_ident(name) {
            return true;
        }
        if attr.meta.require_path_only().is_err() {
            error = Some(syn::Error::new(
                attr.span(),
                format!("write it `#[{name}]`"),
            ));
        }
        found = true;
        false
    });
    match error {
        Some(error) => Err(error),
        None => Ok(found),
    }
}

/// Whether a value written by hand is one `kind` reads: the same rules as the generated `const
/// fn`s, so a default that passes here passes there.
fn reads(kind: Kind, value: &str) -> bool {
    match kind {
        Kind::Str | Kind::Owned => true,
        Kind::Bool => matches!(value, "true" | "false" | "1" | "0"),
        Kind::Int(name) => {
            let Ok(number) = value.parse::<i128>() else {
                return false;
            };
            let (min, max): (i128, i128) = match name {
                "u8" => (0, u8::MAX.into()),
                "u16" => (0, u16::MAX.into()),
                "u32" => (0, u32::MAX.into()),
                "u64" => (0, u64::MAX.into()),
                // The narrowest a target has: what compiles on one compiles on every one.
                "usize" => (0, u32::MAX.into()),
                "i8" => (i8::MIN.into(), i8::MAX.into()),
                "i16" => (i16::MIN.into(), i16::MAX.into()),
                "i32" => (i32::MIN.into(), i32::MAX.into()),
                "i64" => (i64::MIN.into(), i64::MAX.into()),
                _ => (i32::MIN.into(), i32::MAX.into()),
            };
            !value.starts_with('+') && (min..=max).contains(&number)
        }
        Kind::Float(_) => float_syntax(value.as_bytes()),
    }
}

/// `digits [. digits] [e [+-] digits]` or `. digits …`, with a sign in front: a subset of what
/// Rust's `parse::<f64>` takes, so the parse after it never fails.
fn float_syntax(s: &[u8]) -> bool {
    let mut i = 0;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        i += 1;
    }
    let mut digits = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return false;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
            i += 1;
        }
        let start = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == s.len()
}

pub fn env(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand(attr, item) {
        Ok(tokens) => tokens,
        Err(error) => error.to_compile_error(),
    }
}

fn expand(attr: TokenStream, item: TokenStream) -> syn::Result<TokenStream> {
    let args: Args = syn::parse2(attr)?;
    let mut strukt: ItemStruct = syn::parse2(item)?;
    if !strukt.generics.params.is_empty() {
        return Err(syn::Error::new(
            strukt.generics.span(),
            "a frus::env struct has no generic parameters",
        ));
    }
    let Fields::Named(named) = &mut strukt.fields else {
        return Err(syn::Error::new(
            strukt.span(),
            "frus::env reads a struct with named fields: `struct Env { api_url: &'static str }`",
        ));
    };

    let source = Source::new(&args)?;
    let mut fields = Vec::new();
    for field in named.named.iter_mut() {
        let ident = field.ident.clone().expect("named field");
        let default = take(&mut field.attrs, "default")?;
        let marked = take_flag(&mut field.attrs, "obfuscate")?;
        // A key written out may hold small letters too, as a `.env` file's may (milestone 1012);
        // the field's name in capitals is the key otherwise.
        let (key, written) = match take(&mut field.attrs, "key")? {
            Some(key) => (key.value(), true),
            None => (
                ident.to_string().trim_start_matches("r#").to_uppercase(),
                false,
            ),
        };
        if key.is_empty()
            || key.as_bytes()[0].is_ascii_digit()
            || !key.bytes().all(|b| {
                (if written {
                    b.is_ascii_alphabetic()
                } else {
                    b.is_ascii_uppercase()
                }) || b.is_ascii_digit()
                    || b == b'_'
            })
        {
            return Err(syn::Error::new(
                ident.span(),
                if written {
                    format!(
                        "the key `{key}` is not letters, digits and `_`, not starting with a digit"
                    )
                } else {
                    format!(
                        "the key `{key}` is not capitals, digits and `_`, not starting with a \
                         digit: name it with `#[key(\"…\")]`"
                    )
                },
            ));
        }
        let Some((kind, optional)) = kind_of(&field.ty) else {
            return Err(syn::Error::new(
                field.ty.span(),
                "frus::env reads `&'static str`, `String`, `bool`, an integer, `f32` or `f64`, \
                 or an `Option` of one; read anything else as a `String` and parse it",
            ));
        };
        if let Some(default) = &default {
            if optional {
                return Err(syn::Error::new(
                    default.span(),
                    "an `Option` has no default: it is `None` when the key is not given",
                ));
            }
            if !reads(kind, &default.value()) {
                return Err(syn::Error::new(
                    default.span(),
                    format!("the default of `{key}` is not {}", kind.wants()),
                ));
            }
        }
        if marked && !kind.text() {
            return Err(syn::Error::new(
                ident.span(),
                "only text is obfuscated (`&'static str`, `String`): `strings` and `grep` find \
                 text in a binary, not the bytes of a number or a boolean",
            ));
        }
        let fallback = source.file_value(&key);
        fields.push(Field {
            ident,
            ty: field.ty.clone(),
            kind,
            optional,
            key,
            default,
            vis: field.vis.clone(),
            // `obfuscate` on the struct covers its text fields; its numbers stay constants.
            obfuscate: marked || (args.obfuscate && kind.text()),
            fallback,
        });
    }

    let name = &strukt.ident;
    let helpers = format_ident!("__frus_env_{}", name);
    let checks = fields.iter().map(|f| check(f, &source, &helpers));
    let constants = fields
        .iter()
        .filter(|f| f.constant())
        .map(|f| constant(f, &source, &helpers));
    let tracking = source.tracking();
    let values = fields.iter().map(|f| {
        let ident = &f.ident;
        let value = runtime(f, &source, &helpers);
        quote! { #ident: #value }
    });

    Ok(quote! {
        #strukt

        #[doc(hidden)]
        #[allow(non_snake_case, dead_code, clippy::all)]
        mod #helpers {
            /// `true`, `false`, `1` or `0`.
            pub(super) const fn boolean(s: &str) -> ::core::option::Option<bool> {
                match s.as_bytes() {
                    b"true" | b"1" => ::core::option::Option::Some(true),
                    b"false" | b"0" => ::core::option::Option::Some(false),
                    _ => ::core::option::Option::None,
                }
            }

            /// A whole number in `min..=max`: an optional `-`, then digits.
            pub(super) const fn integer(
                s: &str,
                min: i128,
                max: i128,
            ) -> ::core::option::Option<i128> {
                let bytes = s.as_bytes();
                let negative = !bytes.is_empty() && bytes[0] == b'-';
                let mut i = if negative { 1 } else { 0 };
                if i == bytes.len() {
                    return ::core::option::Option::None;
                }
                let mut value: i128 = 0;
                while i < bytes.len() {
                    let digit = bytes[i];
                    if !digit.is_ascii_digit() {
                        return ::core::option::Option::None;
                    }
                    value = match value.checked_mul(10) {
                        ::core::option::Option::Some(v) => v,
                        ::core::option::Option::None => return ::core::option::Option::None,
                    };
                    value = match value.checked_add((digit - b'0') as i128) {
                        ::core::option::Option::Some(v) => v,
                        ::core::option::Option::None => return ::core::option::Option::None,
                    };
                    i += 1;
                }
                if negative {
                    value = -value;
                }
                if value < min || value > max {
                    ::core::option::Option::None
                } else {
                    ::core::option::Option::Some(value)
                }
            }

            /// Whether `s` is a number Rust's float parsing takes (a subset of it).
            pub(super) const fn float(s: &str) -> bool {
                let s = s.as_bytes();
                let mut i = 0;
                if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
                    i += 1;
                }
                let mut digits = 0;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                    digits += 1;
                }
                if i < s.len() && s[i] == b'.' {
                    i += 1;
                    while i < s.len() && s[i].is_ascii_digit() {
                        i += 1;
                        digits += 1;
                    }
                }
                if digits == 0 {
                    return false;
                }
                if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
                    i += 1;
                    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
                        i += 1;
                    }
                    let start = i;
                    while i < s.len() && s[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == start {
                        return false;
                    }
                }
                i == s.len()
            }
        }

        #tracking

        #(#checks)*

        impl #name {
            #(#constants)*

            /// Every value, read once: the build's defines, typed (`#[frus::env]`).
            #[allow(clippy::all)]
            pub fn get() -> &'static Self {
                static VALUES: ::std::sync::OnceLock<#name> = ::std::sync::OnceLock::new();
                VALUES.get_or_init(|| #name { #(#values),* })
            }
        }
    })
}

/// The variable `field` is read from.
fn variable(field: &Field, source: &Source) -> LitStr {
    LitStr::new(
        &format!("{}{}", source.prefix, field.key),
        Span::call_site(),
    )
}

/// The field's text, an `Option<&'static str>` a `const` can read, as tokens: `option_env!` of
/// its variable, else the value the `.env` files give it when the macro read them.
fn read(field: &Field, source: &Source) -> TokenStream {
    let variable = variable(field, source);
    match &field.fallback {
        None => quote! { ::core::option_env!(#variable) },
        Some(value) => quote! {
            match ::core::option_env!(#variable) {
                ::core::option::Option::Some(s) => ::core::option::Option::Some(s),
                ::core::option::Option::None => ::core::option::Option::Some(#value),
            }
        },
    }
}

/// The message of a key that is not given.
fn missing(field: &Field, source: &Source) -> LitStr {
    let key = &field.key;
    let text = match (&source.marker, &source.files) {
        (None, _) => format!(
            "frus::env: `{}{key}` is not set when the crate is compiled",
            source.prefix
        ),
        // Cargo built on its own: the macro read the plain files, and only them.
        (Some(_), Some(files)) => {
            let read = if files.read.is_empty() {
                "no `.env` file is there".to_string()
            } else {
                format!(
                    "{} does not give it",
                    files
                        .read
                        .iter()
                        .map(|(_, name)| format!("`{name}`"))
                        .collect::<Vec<_>>()
                        .join(" and ")
                )
            };
            let file = match &files.flavor {
                Some(flavor) => format!("`.env.{flavor}` or `.env`"),
                None => "`.env`".to_string(),
            };
            format!(
                "frus::env: `{key}` is not given. Cargo built this crate without frus, so \
                 #[frus::env] read the plain `.env` files itself, and {read}. Add a line \
                 `{key}=…` to {file}, or build with `frus run` / `frus build` / `frus test`, which \
                 also read the encrypted files and the flavors' `defines`; or write \
                 `#[default(\"…\")]` on the field"
            )
        }
        (Some(_), None) => match &source.flavor {
            Some(flavor) => format!(
                "frus::env: `{key}` is not given for the flavor `{flavor}`. Give it with a line \
                 `{key}=…` in `.env.{flavor}` (or `.env`), or in the flavor's `defines`, then \
                 run `frus env build` again"
            ),
            None => format!(
                "frus::env: `{key}` is not given. Give it with a line `{key}=…` in the \
                 project's `.env` (or `.env.<flavor>`), with `frus run --define {key}=…` (or \
                 `frus build`), or in a flavor's `defines`; or write `#[default(\"…\")]` on \
                 the field"
            ),
        },
    };
    LitStr::new(&text, field.ident.span())
}

/// The message of a value that does not parse.
fn unreadable(field: &Field) -> LitStr {
    let text = format!(
        "frus::env: the value given for `{}` is not {}",
        field.key,
        field.kind.wants()
    );
    LitStr::new(&text, field.ident.span())
}

/// The `const fn` call that checks `s` for `kind`, true when it reads.
fn parses(kind: Kind, helpers: &syn::Ident) -> TokenStream {
    match kind {
        Kind::Str | Kind::Owned => quote! { { let _ = s; true } },
        Kind::Bool => quote! { #helpers::boolean(s).is_some() },
        Kind::Int(name) => {
            let ty = format_ident!("{}", name);
            quote! { #helpers::integer(s, #ty::MIN as i128, #ty::MAX as i128).is_some() }
        }
        Kind::Float(_) => quote! { #helpers::float(s) },
    }
}

/// The compile-time check of one field.
fn check(field: &Field, source: &Source, helpers: &syn::Ident) -> TokenStream {
    let read = read(field, source);
    let span = field.ident.span();
    let absent = if field.optional || field.default.is_some() {
        quote! { () }
    } else {
        let message = missing(field, source);
        quote_spanned! { span=> ::core::panic!(#message) }
    };
    let parses = parses(field.kind, helpers);
    let message = unreadable(field);
    quote_spanned! { span=>
        const _: () = match #read {
            ::core::option::Option::None => #absent,
            ::core::option::Option::Some(s) => {
                if !(#parses) {
                    ::core::panic!(#message);
                }
            }
        };
    }
}

/// The value of `s`, of the field's kind, in a `const` context (not for `String` or floats).
///
/// A value that does not read becomes the type's zero rather than a second panic: the field's
/// check has already stopped the build with the one error that names it.
fn convert_const(field: &Field, helpers: &syn::Ident) -> TokenStream {
    match field.kind {
        Kind::Str => quote! { s },
        Kind::Bool => quote! {
            match #helpers::boolean(s) {
                ::core::option::Option::Some(b) => b,
                ::core::option::Option::None => false,
            }
        },
        Kind::Int(name) => {
            let ty = format_ident!("{}", name);
            quote! {
                match #helpers::integer(s, #ty::MIN as i128, #ty::MAX as i128) {
                    ::core::option::Option::Some(v) => v as #ty,
                    ::core::option::Option::None => 0,
                }
            }
        }
        Kind::Owned | Kind::Float(_) => unreachable!("not a constant"),
    }
}

/// `Name::KEY`: the field as an associated constant.
fn constant(field: &Field, source: &Source, helpers: &syn::Ident) -> TokenStream {
    let read = read(field, source);
    let ty = &field.ty;
    let vis = &field.vis;
    let key = format_ident!("{}", field.key);
    let convert = convert_const(field, helpers);
    let doc = format!("`{}`, from the build (`#[frus::env]`).", field.key);
    let value = if field.optional {
        quote! {
            match #read {
                ::core::option::Option::Some(s) => ::core::option::Option::Some(#convert),
                ::core::option::Option::None => ::core::option::Option::None,
            }
        }
    } else {
        let absent = match &field.default {
            Some(default) => quote! { { let s = #default; #convert } },
            // The check stops the build; the empty value only keeps this one quiet.
            None => quote! { { let s = ""; #convert } },
        };
        quote! {
            match #read {
                ::core::option::Option::Some(s) => #convert,
                ::core::option::Option::None => #absent,
            }
        }
    };
    quote! {
        #[doc = #doc]
        #[allow(clippy::all)]
        #vis const #key: #ty = #value;
    }
}

/// The field's value at run time, for `get`.
fn runtime(field: &Field, source: &Source, helpers: &syn::Ident) -> TokenStream {
    if field.obfuscate {
        return obfuscated(field, source);
    }
    if field.constant() {
        let key = format_ident!("{}", field.key);
        return quote! { Self::#key };
    }
    let read = read(field, source);
    let convert = match field.kind {
        Kind::Owned => quote! { ::std::string::String::from(s) },
        Kind::Float(name) => {
            let ty = format_ident!("{}", name);
            // The compile-time check took only what this parse takes.
            quote! { s.parse::<#ty>().unwrap_or_default() }
        }
        // A key that names no constant: the constant's conversion, at run time.
        Kind::Str | Kind::Bool | Kind::Int(_) => convert_const(field, helpers),
    };
    if field.optional {
        quote! { #read.map(|s| #convert) }
    } else {
        let default = match &field.default {
            Some(default) => quote! { #default },
            // The compile-time check stops a build without it.
            None => quote! { "" },
        };
        quote! {
            {
                let s: &'static str = match #read {
                    ::core::option::Option::Some(s) => s,
                    ::core::option::Option::None => #default,
                };
                #convert
            }
        }
    }
}

/// The value of an obfuscated field (milestone 967): read here, while the crate compiles, and
/// written as encrypted bytes that decrypt on first access (`obfuscated!`'s keystream).
///
/// `option_env!` would hand the plain text to the generated code, which writes it into the
/// binary; the macro reads the variable itself instead. The field's `const` check still names
/// the variable with `option_env!`, so cargo builds again when it changes, and a missing key
/// still stops the build; the check is evaluated at compile time and leaves no bytes behind.
fn obfuscated(field: &Field, source: &Source) -> TokenStream {
    let given = std::env::var(variable(field, source).value())
        .ok()
        .or_else(|| field.fallback.clone());
    let value = match given {
        Some(value) => Some(value),
        None if field.optional => None,
        // No value and no default: the check stops the build, this only keeps it quiet.
        None => Some(
            field
                .default
                .as_ref()
                .map(LitStr::value)
                .unwrap_or_default(),
        ),
    };
    let reveal = |value: &str| {
        let block = crate::obfuscate::reveal_block(value);
        match field.kind {
            Kind::Owned => quote! { ::std::string::String::from(#block) },
            _ => block,
        }
    };
    match (value, field.optional) {
        (Some(value), true) => {
            let block = reveal(&value);
            quote! { ::core::option::Option::Some(#block) }
        }
        (None, _) => quote! { ::core::option::Option::None },
        (Some(value), false) => reveal(&value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder of the test's own.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("frus-macros-env-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_flavors_variables_are_its_own() {
        assert_eq!(flavor_prefix("dev"), "FRUS_FLAVOR_3_dev_DEFINE_");
        assert_eq!(flavor_marker("dev"), "FRUS_FLAVOR_3_dev_DEFINES");
        // `a` with the key `B_C` and `a_B` with the key `C` do not meet.
        assert_ne!(
            format!("{}B_C", flavor_prefix("a")),
            format!("{}C", flavor_prefix("a_B"))
        );
    }

    #[test]
    fn without_frus_the_files_are_read_as_frus_reads_them() {
        let dir = folder("files");
        std::fs::write(
            dir.join(".env"),
            "API_URL=https://api.example.com\nTITLE=\"Mine # kept\" # dropped\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".env.development"),
            "API_URL=https://dev.example.com\nIMAGES=${API_URL}/img\n",
        )
        .unwrap();
        // An encrypted file is frus's to read.
        std::fs::write(dir.join(".env.prod.encrypted"), "{}").unwrap();

        let files = read_files(&dir, None).unwrap();
        assert_eq!(
            files.values,
            [
                ("API_URL".to_string(), "https://api.example.com".to_string()),
                ("TITLE".to_string(), "Mine # kept".to_string()),
            ]
        );
        assert_eq!(files.read.len(), 1);

        // `dev` reads `.env.development`, after `.env`, whose values it can use.
        let dev = read_files(&dir, Some("dev".to_string())).unwrap();
        let get = |key: &str| {
            dev.values
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("API_URL"), Some("https://dev.example.com"));
        assert_eq!(get("IMAGES"), Some("https://dev.example.com/img"));
        assert_eq!(get("TITLE"), Some("Mine # kept"));
        let names: Vec<&str> = dev.read.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(names, [".env", ".env.development"]);

        let prod = read_files(&dir, Some("prod".to_string())).unwrap();
        assert_eq!(prod.read.len(), 1, "the encrypted file is not read");

        std::fs::write(dir.join(".env.dev"), "A=1\n").unwrap();
        let error = read_files(&dir, Some("dev".to_string())).err().unwrap();
        assert!(error.contains(".env.dev and .env.development"), "{error}");

        std::fs::write(dir.join(".env"), "NOT A LINE\n").unwrap();
        let error = read_files(&dir, None).err().unwrap();
        assert!(error.contains(".env: line 1"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_value_from_the_files_gives_way_to_the_variable() {
        let field = Field {
            ident: format_ident!("api_url"),
            ty: syn::parse_quote!(&'static str),
            kind: Kind::Str,
            optional: false,
            key: "API_URL".to_string(),
            default: None,
            vis: syn::parse_quote!(pub),
            obfuscate: false,
            fallback: Some("https://api.example.com".to_string()),
        };
        let source = Source {
            prefix: PREFIX.to_string(),
            flavor: None,
            marker: Some(BY_FRUS.to_string()),
            files: Some(Files {
                values: vec![],
                read: vec![],
                flavor: None,
            }),
        };
        let out = read(&field, &source).to_string();
        assert!(
            out.contains("option_env ! (\"FRUS_DEFINE_API_URL\")"),
            "{out}"
        );
        assert!(out.contains("\"https://api.example.com\""), "{out}");
        let message = missing(&field, &source).value();
        assert!(message.contains("without frus"), "{message}");
        assert!(message.contains("no `.env` file is there"), "{message}");
        let tracking = source.tracking().to_string();
        assert!(tracking.contains("FRUS_DEFINES"), "{tracking}");

        // In a build frus started, the message is about frus's sources.
        let by_frus = Source {
            files: None,
            ..source
        };
        let message = missing(&field, &by_frus).value();
        assert!(message.contains("frus run --define API_URL="), "{message}");
        assert!(!message.contains("without frus"), "{message}");
    }

    #[test]
    fn a_flavors_struct_reads_its_variables() {
        let item: TokenStream = quote! {
            pub struct Prod {
                #[key("API_URL")]
                pub api_url: Option<&'static str>,
            }
        };
        let out = expand(quote! { flavor = "prod" }, item)
            .unwrap()
            .to_string();
        assert!(
            out.contains("\"FRUS_FLAVOR_4_prod_DEFINE_API_URL\""),
            "{out}"
        );
        assert!(out.contains("\"FRUS_FLAVOR_4_prod_DEFINES\""), "{out}");
        let both = expand(
            quote! { flavor = "prod", prefix = "MINE_" },
            quote! { struct E { a: Option<&'static str> } },
        );
        assert!(both.is_err());
        let bad = expand(
            quote! { flavor = "a b" },
            quote! { struct E { a: Option<&'static str> } },
        );
        assert!(bad.is_err());
    }

    #[test]
    fn obfuscated_fields_carry_no_plain_text() {
        let item: TokenStream = quote! {
            pub struct Env {
                #[obfuscate]
                #[default("https://plain-default.example")]
                pub api_url: &'static str,
                #[obfuscate]
                pub token: Option<String>,
                pub retries: u16,
            }
        };
        let out = env(TokenStream::new(), item).to_string();
        assert!(!out.contains("plain-default"), "{out}");
        assert!(
            !out.contains("const API_URL"),
            "an obfuscated field is no constant"
        );
        assert!(out.contains("const RETRIES"));
        assert!(
            !out.contains("obfuscate"),
            "the helper attribute is taken off"
        );

        // On the struct: its text, not its numbers.
        let item: TokenStream = quote! {
            struct Env {
                #[default("https://plain-default.example")]
                api_url: &'static str,
                #[default("3")]
                retries: u16,
            }
        };
        let out = env(quote! { obfuscate }, item).to_string();
        assert!(!out.contains("plain-default"), "{out}");
        assert!(out.contains("const RETRIES"));
        let out = env(
            quote! { obfuscate = false },
            quote! { struct Env { #[default("https://plain-default.example")] api_url: &'static str } },
        )
        .to_string();
        assert!(out.contains("plain-default"));

        let error = env(
            TokenStream::new(),
            quote! { struct Env { #[obfuscate] retries: u16 } },
        )
        .to_string();
        assert!(error.contains("only text is obfuscated"), "{error}");
        let error = env(
            TokenStream::new(),
            quote! { struct Env { #[obfuscate(yes)] url: String } },
        )
        .to_string();
        assert!(error.contains("write it `#[obfuscate]`"), "{error}");
    }

    #[test]
    fn a_written_key_may_hold_small_letters() {
        // A `.env` file's `apiUrl` (milestone 1012): read, and no constant named by it.
        let out = env(
            TokenStream::new(),
            quote! {
                struct Env {
                    #[key("apiUrl")]
                    api_url: &'static str,
                    #[key("retryCount")]
                    retries: Option<u16>,
                    #[key("TIMEOUT")]
                    timeout: u32,
                }
            },
        )
        .to_string();
        assert!(!out.contains("compile_error"), "{out}");
        assert!(out.contains("\"FRUS_DEFINE_apiUrl\""), "{out}");
        assert!(out.contains("\"FRUS_DEFINE_retryCount\""), "{out}");
        assert!(!out.contains("const apiUrl") && !out.contains("const retryCount"));
        assert!(out.contains("const TIMEOUT"));
        assert!(!constant_name("_") && !constant_name("__1"));

        // The field's own name stays capitals only, and a written key is still a name.
        let error = env(
            TokenStream::new(),
            quote! { struct Env { #[key("api-url")] api_url: &'static str } },
        )
        .to_string();
        assert!(error.contains("not letters, digits and `_`"), "{error}");
        let error = env(
            TokenStream::new(),
            quote! { struct Env { #[key("1st")] first: &'static str } },
        )
        .to_string();
        assert!(error.contains("not starting with a digit"), "{error}");
    }

    #[test]
    fn defaults_follow_the_generated_rules() {
        assert!(reads(Kind::Bool, "true") && reads(Kind::Bool, "0"));
        assert!(!reads(Kind::Bool, "yes"));
        assert!(reads(Kind::Int("u16"), "65535"));
        assert!(!reads(Kind::Int("u16"), "65536"));
        assert!(!reads(Kind::Int("u8"), "-1"));
        assert!(
            !reads(Kind::Int("u8"), "+1"),
            "the const parser takes no plus"
        );
        assert!(reads(Kind::Int("i8"), "-128"));
        for good in ["1", "-1.5", ".5", "1.", "2e10", "1.5E-3", "+3"] {
            assert!(float_syntax(good.as_bytes()), "{good}");
            assert!(good.parse::<f64>().is_ok(), "{good} parses in Rust too");
        }
        for bad in ["", ".", "e5", "1e", "1.2.3", "inf", "NaN", "1 "] {
            assert!(!float_syntax(bad.as_bytes()), "{bad}");
        }
    }

    #[test]
    fn the_types_it_reads() {
        let kind = |src: &str| kind_of(&syn::parse_str::<Type>(src).unwrap());
        assert!(matches!(kind("&'static str"), Some((Kind::Str, false))));
        assert!(matches!(kind("String"), Some((Kind::Owned, false))));
        assert!(matches!(
            kind("Option<u16>"),
            Some((Kind::Int("u16"), true))
        ));
        assert!(kind("&str").is_none(), "a borrow that is not static");
        assert!(kind("Option<Option<u8>>").is_none());
        assert!(kind("Vec<u8>").is_none());
        assert!(kind("u128").is_none());
    }
}
