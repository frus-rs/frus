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

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Fields, GenericArgument, ItemStruct, LitStr, PathArguments, Token, Type};

/// The variable a key is read from, unless the struct says otherwise.
const PREFIX: &str = "FRUS_DEFINE_";

/// `#[frus::env]`, `#[frus::env(prefix = "…")]`, `#[frus::env(obfuscate)]`.
struct Args {
    prefix: String,
    /// `obfuscate` or `obfuscate = true` (milestone 967): every text field is obfuscated.
    obfuscate: bool,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut prefix = PREFIX.to_string();
        let mut obfuscate = false;
        while !input.is_empty() {
            let name: syn::Ident = input.parse()?;
            if name == "prefix" {
                input.parse::<Token![=]>()?;
                prefix = input.parse::<LitStr>()?.value();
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
                    "frus::env takes `prefix = \"…\"` and `obfuscate`",
                ));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Args { prefix, obfuscate })
    }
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
        });
    }

    let name = &strukt.ident;
    let helpers = format_ident!("__frus_env_{}", name);
    let prefix = &args.prefix;

    let checks = fields.iter().map(|f| check(f, prefix, &helpers));
    let constants = fields
        .iter()
        .filter(|f| f.constant())
        .map(|f| constant(f, prefix, &helpers));
    let values = fields.iter().map(|f| {
        let ident = &f.ident;
        let value = runtime(f, prefix, &helpers);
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
fn variable(field: &Field, prefix: &str) -> LitStr {
    LitStr::new(&format!("{prefix}{}", field.key), Span::call_site())
}

/// `option_env!` of the field's variable, as tokens.
fn read(field: &Field, prefix: &str) -> TokenStream {
    let variable = variable(field, prefix);
    quote! { ::core::option_env!(#variable) }
}

/// The message of a key that is not given.
fn missing(field: &Field, prefix: &str) -> LitStr {
    let key = &field.key;
    let text = if prefix == PREFIX {
        format!(
            "frus::env: `{key}` is not given. Give it with a line `{key}=…` in the project's \
             `.env` (or `.env.<flavor>`), with `frus run --define {key}=…` (or `frus build`), \
             or in a flavor's `defines`; or write `#[default(\"…\")]` on the field"
        )
    } else {
        format!("frus::env: `{prefix}{key}` is not set when the crate is compiled")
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
fn check(field: &Field, prefix: &str, helpers: &syn::Ident) -> TokenStream {
    let read = read(field, prefix);
    let span = field.ident.span();
    let absent = if field.optional || field.default.is_some() {
        quote! { () }
    } else {
        let message = missing(field, prefix);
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
fn constant(field: &Field, prefix: &str, helpers: &syn::Ident) -> TokenStream {
    let read = read(field, prefix);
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
fn runtime(field: &Field, prefix: &str, helpers: &syn::Ident) -> TokenStream {
    if field.obfuscate {
        return obfuscated(field, prefix);
    }
    if field.constant() {
        let key = format_ident!("{}", field.key);
        return quote! { Self::#key };
    }
    let read = read(field, prefix);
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
fn obfuscated(field: &Field, prefix: &str) -> TokenStream {
    let given = std::env::var(variable(field, prefix).value()).ok();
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
