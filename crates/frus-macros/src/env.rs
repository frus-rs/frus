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
//! The parsing is a handful of `const fn`s in a hidden module beside the struct, used by the
//! checks and the values alike, so what compiles is what reads.

use proc_macro2::{Span, TokenStream};
use quote::{format_ident, quote, quote_spanned};
use syn::parse::{Parse, ParseStream};
use syn::spanned::Spanned;
use syn::{Attribute, Fields, GenericArgument, ItemStruct, LitStr, PathArguments, Token, Type};

/// The variable a key is read from, unless the struct says otherwise.
const PREFIX: &str = "FRUS_DEFINE_";

/// `#[frus::env]` or `#[frus::env(prefix = "…")]`.
struct Args {
    prefix: String,
}

impl Parse for Args {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut prefix = PREFIX.to_string();
        while !input.is_empty() {
            let name: syn::Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: LitStr = input.parse()?;
            if name == "prefix" {
                prefix = value.value();
            } else {
                return Err(syn::Error::new(
                    name.span(),
                    "frus::env takes `prefix = \"…\"` only",
                ));
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(Args { prefix })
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
        let key = match take(&mut field.attrs, "key")? {
            Some(key) => key.value(),
            None => ident.to_string().trim_start_matches("r#").to_uppercase(),
        };
        if key.is_empty()
            || key.as_bytes()[0].is_ascii_digit()
            || !key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(syn::Error::new(
                ident.span(),
                format!(
                    "the key `{key}` is not capitals, digits and `_`, not starting with a digit"
                ),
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
        fields.push(Field {
            ident,
            ty: field.ty.clone(),
            kind,
            optional,
            key,
            default,
            vis: field.vis.clone(),
        });
    }

    let name = &strukt.ident;
    let helpers = format_ident!("__frus_env_{}", name);
    let prefix = &args.prefix;

    let checks = fields.iter().map(|f| check(f, prefix, &helpers));
    let constants = fields
        .iter()
        .filter(|f| f.kind.constant())
        .map(|f| constant(f, prefix, &helpers));
    let values = fields.iter().map(|f| {
        let ident = &f.ident;
        let value = runtime(f, prefix);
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
fn runtime(field: &Field, prefix: &str) -> TokenStream {
    if field.kind.constant() {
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
        _ => unreachable!("a constant"),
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

#[cfg(test)]
mod tests {
    use super::*;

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
