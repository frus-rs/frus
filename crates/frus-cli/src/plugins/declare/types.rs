// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The plugin's own types a declaration uses, read from its sources as `serde` writes them:
//! a struct is a map keyed by its fields' names on the wire, a unit enum the name of its
//! variant. `rename` and `rename_all` are followed; what changes the shape further
//! (`flatten`, `tag`, `untagged`...) is refused by name.

use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{Attribute, Error, Fields, ItemEnum, ItemStruct, LitStr};

use super::model::{docs, Shape};

/// A struct or a unit enum of the plugin's.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TypeDef {
    Struct(StructDef),
    Enum(EnumDef),
}

impl TypeDef {
    pub(crate) fn name(&self) -> &str {
        match self {
            TypeDef::Struct(s) => &s.name,
            TypeDef::Enum(e) => &e.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StructDef {
    pub name: String,
    pub docs: Vec<String>,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Field {
    /// The Rust name: `charge_level`.
    pub ident: String,
    /// The name on the wire, after `rename` and `rename_all`.
    pub wire: String,
    pub docs: Vec<String>,
    pub shape: Shape,
    /// `#[serde(default)]` or `skip_serializing_if`: may be absent from the map.
    pub may_be_absent: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EnumDef {
    pub name: String,
    pub docs: Vec<String>,
    pub variants: Vec<Variant>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Variant {
    /// The Rust name: `Charging`.
    pub ident: String,
    /// The text on the wire: `charging`.
    pub wire: String,
    pub docs: Vec<String>,
}

/// What `#[serde(...)]` says that matters here.
#[derive(Default)]
struct Serde {
    rename: Option<String>,
    rename_all: Option<String>,
    with: Option<String>,
    skip: bool,
    may_be_absent: bool,
}

/// The `serde` attributes that change a value's shape beyond names: refused.
const SHAPE_CHANGING: &[&str] = &[
    "flatten",
    "tag",
    "content",
    "untagged",
    "transparent",
    "from",
    "into",
    "try_from",
    "remote",
    "rename_all_fields",
    "serialize_with",
    "deserialize_with",
    "getter",
];

fn read_serde(attrs: &[Attribute], what: &str) -> Result<Serde, Error> {
    let mut serde = Serde::default();
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            let key = meta
                .path
                .get_ident()
                .map(ToString::to_string)
                .unwrap_or_default();
            if SHAPE_CHANGING.contains(&key.as_str()) {
                return Err(meta.error(format!(
                    "`#[serde({key})]` on {what} changes its shape on the wire, which the other \
                     sides cannot follow: keep the plugin's types plain"
                )));
            }
            match key.as_str() {
                "rename" | "rename_all" => {
                    if meta.input.peek(syn::token::Paren) {
                        return Err(meta.error(format!(
                            "`{key}(serialize = .., deserialize = ..)`: one name both ways, so \
                             every side reads what it writes"
                        )));
                    }
                    let text: LitStr = meta.value()?.parse()?;
                    if key == "rename" {
                        serde.rename = Some(text.value());
                    } else {
                        serde.rename_all = Some(text.value());
                    }
                }
                "with" => {
                    let text: LitStr = meta.value()?.parse()?;
                    serde.with = Some(text.value());
                }
                "skip" => serde.skip = true,
                // Left out of the map Rust writes, sometimes or always: the other sides read
                // the type's default then.
                "skip_serializing" => serde.may_be_absent = true,
                "default" | "skip_serializing_if" => {
                    serde.may_be_absent = true;
                    skip_value(&meta)?;
                }
                _ => skip_value(&meta)?,
            }
            Ok(())
        })?;
    }
    Ok(serde)
}

/// Passes over `= value` or `(...)` after a key this reader ignores.
fn skip_value(meta: &syn::meta::ParseNestedMeta) -> Result<(), Error> {
    if meta.input.peek(syn::Token![=]) {
        let _: syn::Expr = meta.value()?.parse()?;
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|inner| skip_value(&inner))?;
    }
    Ok(())
}

/// `rename_all = "rule"` applied to a field (`snake_case` in Rust), as `serde` applies it.
fn rename_field(rule: &str, name: &str, at: proc_macro2::Span) -> Result<String, Error> {
    Ok(match rule {
        "lowercase" | "snake_case" => name.to_string(),
        "UPPERCASE" | "SCREAMING_SNAKE_CASE" => name.to_ascii_uppercase(),
        "PascalCase" => super::model::upper_camel(name),
        "camelCase" => super::model::lower_camel(name),
        "kebab-case" => name.replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => name.replace('_', "-").to_ascii_uppercase(),
        other => return Err(Error::new(at, format!("no rename rule `{other}`"))),
    })
}

/// `rename_all = "rule"` applied to a variant (`PascalCase` in Rust), as `serde` applies it.
fn rename_variant(rule: &str, name: &str, at: proc_macro2::Span) -> Result<String, Error> {
    let snake = || {
        let mut out = String::new();
        for (i, ch) in name.char_indices() {
            if i > 0 && ch.is_uppercase() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        }
        out
    };
    Ok(match rule {
        "PascalCase" => name.to_string(),
        "lowercase" => name.to_ascii_lowercase(),
        "UPPERCASE" => name.to_ascii_uppercase(),
        "camelCase" => {
            let mut chars = name.chars();
            match chars.next() {
                Some(first) => first.to_ascii_lowercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        }
        "snake_case" => snake(),
        "SCREAMING_SNAKE_CASE" => snake().to_ascii_uppercase(),
        "kebab-case" => snake().replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => snake().replace('_', "-").to_ascii_uppercase(),
        other => return Err(Error::new(at, format!("no rename rule `{other}`"))),
    })
}

/// A struct with named fields, read as the wire sees it.
pub(crate) fn read_struct(item: &ItemStruct) -> Result<TypeDef, Error> {
    let name = item.ident.to_string();
    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            format!("`{name}` is generic: a plugin's types are plain"),
        ));
    }
    let container = read_serde(&item.attrs, &format!("`{name}`"))?;
    let fields = match &item.fields {
        Fields::Named(named) => &named.named,
        Fields::Unit => {
            return Err(Error::new(
                item.span(),
                format!("`{name}` has no fields: a unit struct is null on the wire; use `()`"),
            ))
        }
        Fields::Unnamed(_) => {
            return Err(Error::new(
                item.span(),
                format!(
                    "`{name}` is a tuple struct: its fields have no names on the other side; \
                     name them"
                ),
            ))
        }
    };
    let mut out = Vec::new();
    for field in fields {
        let ident = field.ident.as_ref().expect("named").unraw().to_string();
        let attrs = read_serde(&field.attrs, &format!("`{name}::{ident}`"))?;
        if attrs.skip {
            continue;
        }
        let mut shape = Shape::of(&field.ty)
            .map_err(|error| Error::new(error.span(), format!("`{name}::{ident}`: {error}")))?;
        if let Some(with) = &attrs.with {
            if with != "serde_bytes" {
                return Err(Error::new(
                    field.span(),
                    format!(
                        "`{name}::{ident}`: `with = \"{with}\"` changes the field's shape on the \
                         wire; only `serde_bytes` is understood"
                    ),
                ));
            }
            shape = match shape {
                Shape::List(inner) if *inner == Shape::Int => Shape::Bytes,
                Shape::Optional(inner) if *inner == Shape::List(Box::new(Shape::Int)) => {
                    Shape::Optional(Box::new(Shape::Bytes))
                }
                Shape::Bytes => Shape::Bytes,
                _ => {
                    return Err(Error::new(
                        field.ty.span(),
                        format!("`{name}::{ident}`: `serde_bytes` goes on a `Vec<u8>`"),
                    ))
                }
            };
        }
        let wire = match (&attrs.rename, &container.rename_all) {
            (Some(rename), _) => rename.clone(),
            (None, Some(rule)) => rename_field(rule, &ident, item.span())?,
            (None, None) => ident.clone(),
        };
        out.push(Field {
            ident,
            wire,
            docs: docs(&field.attrs),
            shape,
            may_be_absent: attrs.may_be_absent || container.may_be_absent,
        });
    }
    Ok(TypeDef::Struct(StructDef {
        name,
        docs: docs(&item.attrs),
        fields: out,
    }))
}

/// An enum of plain variants, each its name on the wire.
pub(crate) fn read_enum(item: &ItemEnum) -> Result<TypeDef, Error> {
    let name = item.ident.to_string();
    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            format!("`{name}` is generic: a plugin's types are plain"),
        ));
    }
    let container = read_serde(&item.attrs, &format!("`{name}`"))?;
    let mut variants = Vec::new();
    for variant in &item.variants {
        let ident = variant.ident.unraw().to_string();
        if !matches!(variant.fields, Fields::Unit) {
            return Err(Error::new(
                variant.span(),
                format!(
                    "`{name}::{ident}` carries data: only enums of plain variants map to the \
                     other sides' enums; put the data in a struct"
                ),
            ));
        }
        let attrs = read_serde(&variant.attrs, &format!("`{name}::{ident}`"))?;
        if attrs.skip {
            continue;
        }
        let wire = match (&attrs.rename, &container.rename_all) {
            (Some(rename), _) => rename.clone(),
            (None, Some(rule)) => rename_variant(rule, &ident, item.span())?,
            (None, None) => ident.clone(),
        };
        variants.push(Variant {
            ident,
            wire,
            docs: docs(&variant.attrs),
        });
    }
    Ok(TypeDef::Enum(EnumDef {
        name,
        docs: docs(&item.attrs),
        variants,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(source: &str) -> Result<TypeDef, String> {
        let file = syn::parse_file(source).unwrap();
        match &file.items[0] {
            syn::Item::Struct(s) => read_struct(s),
            syn::Item::Enum(e) => read_enum(e),
            _ => unreachable!(),
        }
        .map_err(|e| e.to_string())
    }

    #[test]
    fn names_on_the_wire_follow_serde() {
        let TypeDef::Struct(s) = one(r#"#[serde(rename_all = "camelCase")]
            struct Reading { charge_level: f64, #[serde(rename = "st")] state: State,
                #[serde(skip)] cache: u8, #[serde(default, with = "serde_bytes")] raw: Vec<u8>,
                #[serde(skip_serializing_if = "Option::is_none")] note: Option<String>,
                #[serde(skip_serializing)] local: u8 }"#)
        .unwrap() else {
            panic!()
        };
        let wires: Vec<&str> = s.fields.iter().map(|f| f.wire.as_str()).collect();
        assert_eq!(wires, ["chargeLevel", "st", "raw", "note", "local"]);
        // Never written by Rust: the other sides read its default.
        assert!(s.fields[4].may_be_absent);
        assert_eq!(s.fields[2].shape, Shape::Bytes);
        assert!(s.fields[2].may_be_absent && s.fields[3].may_be_absent);
        assert!(!s.fields[0].may_be_absent);

        let TypeDef::Enum(e) = one(r#"#[serde(rename_all = "snake_case")]
            enum State { Charging, NotCharging, #[serde(rename = "?")] Unknown }"#)
        .unwrap() else {
            panic!()
        };
        let wires: Vec<&str> = e.variants.iter().map(|v| v.wire.as_str()).collect();
        assert_eq!(wires, ["charging", "not_charging", "?"]);
        let TypeDef::Enum(e) =
            one(r#"#[serde(rename_all = "SCREAMING-KEBAB-CASE")] enum S { NotCharging }"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(e.variants[0].wire, "NOT-CHARGING");
    }

    #[test]
    fn what_the_other_sides_cannot_follow_is_named() {
        for (source, wanted) in [
            (
                r#"#[serde(tag = "type")] enum E { A }"#,
                "`#[serde(tag)]` on `E`",
            ),
            ("enum E { A(u8) }", "`E::A` carries data"),
            ("struct P(f64, f64);", "tuple struct"),
            ("struct G<T> { t: T }", "generic"),
            ("struct F { #[serde(flatten)] inner: Other }", "`F::inner`"),
            ("struct W { big: u128 }", "`W::big`: `u128`"),
            (
                r#"struct B { #[serde(with = "hex")] raw: Vec<u8> }"#,
                "only `serde_bytes`",
            ),
        ] {
            let error = one(source).unwrap_err();
            assert!(error.contains(wanted), "{source}: {error}");
        }
    }
}
