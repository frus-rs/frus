// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The plugin's own types a declaration uses, read from its sources as `serde` writes them:
//! a struct is a map keyed by its fields' names on the wire, a field marked `flatten` lending
//! its own entries to that map. An enum of plain variants is the name of its variant; an enum
//! whose variants carry data (milestone 881) is written as `serde` tags it: by default a map of
//! one entry, the variant's name to its data; with `tag`, the name beside the fields in one
//! map; with `tag` and `content`, the name and the data under those two keys; `untagged`
//! (milestone 885), the data alone, read back by the first variant that takes it. `rename`,
//! `rename_all` and `rename_all_fields` are followed; what the other sides cannot follow
//! (`transparent`, a custom serializer...) is refused by name.

use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{Attribute, Error, Fields, ItemEnum, ItemStruct, LitStr};

use super::model::{docs, Shape};

/// A struct or an enum of the plugin's.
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

    /// The shapes of what it holds: its fields', or its variants' data.
    pub(crate) fn inner_shapes(&self) -> Vec<&Shape> {
        match self {
            TypeDef::Struct(s) => s.fields.iter().map(|f| &f.shape).collect(),
            TypeDef::Enum(e) => e
                .variants
                .iter()
                .flat_map(|v| match &v.data {
                    VariantData::Unit => Vec::new(),
                    VariantData::Newtype(shape) => vec![shape],
                    VariantData::Tuple(shapes) => shapes.iter().collect(),
                    VariantData::Struct(fields) => fields.iter().map(|f| &f.shape).collect(),
                })
                .collect(),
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
    /// `#[serde(flatten)]`: a struct whose entries are written into this one's map, or a map
    /// holding the entries no other field takes.
    pub flatten: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EnumDef {
    pub name: String,
    pub docs: Vec<String>,
    pub variants: Vec<Variant>,
    pub tagging: Tagging,
}

impl EnumDef {
    /// Every variant a bare name, tagged as `serde` does by default: on the wire the name
    /// alone, on the other sides their own enums (a Java `enum`, a Swift `enum: String`).
    pub(crate) fn is_plain(&self) -> bool {
        self.tagging == Tagging::External
            && self.variants.iter().all(|v| v.data == VariantData::Unit)
    }
}

/// How `serde` writes which variant a value is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tagging {
    /// The default: a unit variant is its name; any other a map of one entry, its name to its
    /// data.
    External,
    /// `#[serde(tag = "type")]`: one map, the name under `tag` beside the variant's fields.
    Internal { tag: String },
    /// `#[serde(tag = "t", content = "c")]`: the name under `tag`, the data under `content`
    /// (absent for a unit variant).
    Adjacent { tag: String, content: String },
    /// `#[serde(untagged)]` (milestone 885): the variant's data alone (null for a unit
    /// variant); read back by trying each variant in the order declared, the first that reads
    /// the value winning, as `serde` does.
    Untagged,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Variant {
    /// The Rust name: `Charging`.
    pub ident: String,
    /// The text on the wire: `charging`.
    pub wire: String,
    pub docs: Vec<String>,
    pub data: VariantData,
}

/// What a variant carries.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum VariantData {
    /// Nothing: `Charging`.
    Unit,
    /// One value: `Circle(f64)`.
    Newtype(Shape),
    /// Values in order, a list on the wire: `Pair(i32, i32)`.
    Tuple(Vec<Shape>),
    /// Named fields, a map on the wire: `Rect { w: u16, h: u16 }`.
    Struct(Vec<Field>),
}

/// What `#[serde(...)]` says that matters here.
#[derive(Default)]
struct Serde {
    rename: Option<String>,
    rename_all: Option<String>,
    rename_all_fields: Option<String>,
    tag: Option<String>,
    content: Option<String>,
    untagged: bool,
    with: Option<String>,
    skip: bool,
    flatten: bool,
    may_be_absent: bool,
}

/// The `serde` attributes that change a value's shape beyond what the other sides follow:
/// refused, each with why.
const SHAPE_CHANGING: &[(&str, &str)] = &[
    ("transparent", "write the inner value's type instead"),
    ("from", "a conversion the other sides cannot run"),
    ("into", "a conversion the other sides cannot run"),
    ("try_from", "a conversion the other sides cannot run"),
    ("remote", "declare the plugin's own type"),
    ("serialize_with", "a serializer the other sides cannot run"),
    (
        "deserialize_with",
        "a deserializer the other sides cannot run",
    ),
    ("getter", "declare the plugin's own type"),
    ("variant_identifier", "keep the plugin's types plain"),
    ("field_identifier", "keep the plugin's types plain"),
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
            if let Some((_, why)) = SHAPE_CHANGING.iter().find(|(k, _)| *k == key) {
                return Err(meta.error(format!(
                    "`#[serde({key})]` on {what} changes its shape on the wire in a way the \
                     other sides cannot follow: {why}"
                )));
            }
            match key.as_str() {
                "rename" | "rename_all" | "rename_all_fields" => {
                    if meta.input.peek(syn::token::Paren) {
                        return Err(meta.error(format!(
                            "`{key}(serialize = .., deserialize = ..)`: one name both ways, so \
                             every side reads what it writes"
                        )));
                    }
                    let text: LitStr = meta.value()?.parse()?;
                    let slot = match key.as_str() {
                        "rename" => &mut serde.rename,
                        "rename_all" => &mut serde.rename_all,
                        _ => &mut serde.rename_all_fields,
                    };
                    *slot = Some(text.value());
                }
                "tag" | "content" => {
                    let text: LitStr = meta.value()?.parse()?;
                    if key == "tag" {
                        serde.tag = Some(text.value());
                    } else {
                        serde.content = Some(text.value());
                    }
                }
                "with" => {
                    let text: LitStr = meta.value()?.parse()?;
                    serde.with = Some(text.value());
                }
                "skip" => serde.skip = true,
                "untagged" => serde.untagged = true,
                "flatten" => serde.flatten = true,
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

/// The shape of a field (named or not), with `with = "serde_bytes"` followed.
fn field_shape(field: &syn::Field, attrs: &Serde, what: &str) -> Result<Shape, Error> {
    let shape = Shape::of(&field.ty)
        .map_err(|error| Error::new(error.span(), format!("{what}: {error}")))?;
    let Some(with) = &attrs.with else {
        return Ok(shape);
    };
    if with != "serde_bytes" {
        return Err(Error::new(
            field.span(),
            format!(
                "{what}: `with = \"{with}\"` changes the field's shape on the wire; only \
                 `serde_bytes` is understood"
            ),
        ));
    }
    Ok(match shape {
        Shape::List(inner) if *inner == Shape::Int => Shape::Bytes,
        Shape::Optional(inner) if *inner == Shape::List(Box::new(Shape::Int)) => {
            Shape::Optional(Box::new(Shape::Bytes))
        }
        Shape::Bytes => Shape::Bytes,
        _ => {
            return Err(Error::new(
                field.ty.span(),
                format!("{what}: `serde_bytes` goes on a `Vec<u8>`"),
            ))
        }
    })
}

/// Named fields as the wire sees them: `owner` names them in messages (`Reading`,
/// `Shape::Rect`), `rule` is the `rename_all` that applies, `absent` whether the container
/// lets every field be absent (`#[serde(default)]` on it).
fn read_fields(
    fields: &syn::FieldsNamed,
    owner: &str,
    rule: Option<&str>,
    absent: bool,
    at: proc_macro2::Span,
) -> Result<Vec<Field>, Error> {
    let mut out = Vec::new();
    for field in &fields.named {
        let ident = field.ident.as_ref().expect("named").unraw().to_string();
        let what = format!("`{owner}::{ident}`");
        let attrs = read_serde(&field.attrs, &what)?;
        if attrs.skip {
            continue;
        }
        let shape = field_shape(field, &attrs, &what)?;
        if attrs.flatten && !matches!(shape, Shape::Named(_) | Shape::Map(_)) {
            return Err(Error::new(
                field.ty.span(),
                format!(
                    "{what}: `flatten` takes a struct or an enum of the plugin's, whose entries \
                     join this one's, or a map of text keys, which takes the entries no field \
                     does"
                ),
            ));
        }
        let wire = match (&attrs.rename, rule) {
            (Some(rename), _) => rename.clone(),
            (None, Some(rule)) => rename_field(rule, &ident, at)?,
            (None, None) => ident.clone(),
        };
        out.push(Field {
            ident,
            wire,
            docs: docs(&field.attrs),
            shape,
            may_be_absent: attrs.may_be_absent || absent,
            flatten: attrs.flatten,
        });
    }
    Ok(out)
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
    if container.tag.is_some() || container.content.is_some() {
        return Err(Error::new(
            item.span(),
            format!("`{name}`: `tag` and `content` are for an enum's variants"),
        ));
    }
    let fields = match &item.fields {
        Fields::Named(named) => named,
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
    let fields = read_fields(
        fields,
        &name,
        container.rename_all.as_deref(),
        container.may_be_absent,
        item.span(),
    )?;
    if fields
        .iter()
        .filter(|f| f.flatten && matches!(f.shape, Shape::Map(_)))
        .count()
        > 1
    {
        return Err(Error::new(
            item.span(),
            format!(
                "`{name}` flattens two maps: the entries no field takes go into one, and the \
                 other sides would not know which"
            ),
        ));
    }
    Ok(TypeDef::Struct(StructDef {
        name,
        docs: docs(&item.attrs),
        fields,
    }))
}

/// An enum, its variants plain or carrying data, tagged as `serde` tags it.
pub(crate) fn read_enum(item: &ItemEnum) -> Result<TypeDef, Error> {
    let name = item.ident.to_string();
    if !item.generics.params.is_empty() {
        return Err(Error::new(
            item.generics.span(),
            format!("`{name}` is generic: a plugin's types are plain"),
        ));
    }
    let container = read_serde(&item.attrs, &format!("`{name}`"))?;
    if container.untagged && (container.tag.is_some() || container.content.is_some()) {
        return Err(Error::new(
            item.span(),
            format!("`{name}`: `untagged` writes no tag; leave out `tag` and `content`"),
        ));
    }
    let tagging = match (&container.tag, &container.content) {
        (None, None) if container.untagged => Tagging::Untagged,
        (None, None) => Tagging::External,
        (Some(tag), None) => Tagging::Internal { tag: tag.clone() },
        (Some(tag), Some(content)) => {
            if tag == content {
                return Err(Error::new(
                    item.span(),
                    format!("`{name}`: `tag` and `content` are one key, `{tag}`"),
                ));
            }
            Tagging::Adjacent {
                tag: tag.clone(),
                content: content.clone(),
            }
        }
        (None, Some(_)) => {
            return Err(Error::new(
                item.span(),
                format!("`{name}`: `content` goes with `tag`"),
            ))
        }
    };
    let mut variants = Vec::new();
    for variant in &item.variants {
        let ident = variant.ident.unraw().to_string();
        let what = format!("`{name}::{ident}`");
        let attrs = read_serde(&variant.attrs, &what)?;
        if attrs.skip {
            continue;
        }
        if attrs.flatten {
            return Err(Error::new(
                variant.span(),
                format!("{what}: `flatten` goes on a field"),
            ));
        }
        if attrs.untagged {
            return Err(Error::new(
                variant.span(),
                format!(
                    "{what}: an untagged variant among tagged ones is not followed by the other \
                     sides; make the whole enum `untagged`, or tag this variant too"
                ),
            ));
        }
        let data = match &variant.fields {
            Fields::Unit => VariantData::Unit,
            Fields::Unnamed(unnamed) => {
                let mut shapes = Vec::new();
                for (i, field) in unnamed.unnamed.iter().enumerate() {
                    let what = format!("`{name}::{ident}.{i}`");
                    let field_attrs = read_serde(&field.attrs, &what)?;
                    if field_attrs.skip || field_attrs.flatten {
                        return Err(Error::new(
                            field.span(),
                            format!("{what}: a value of a tuple variant is always written"),
                        ));
                    }
                    shapes.push(field_shape(field, &field_attrs, &what)?);
                }
                match shapes.len() {
                    0 => {
                        return Err(Error::new(
                            variant.span(),
                            format!("{what} holds an empty tuple: make it a unit variant"),
                        ))
                    }
                    1 => VariantData::Newtype(shapes.pop().expect("one")),
                    _ => VariantData::Tuple(shapes),
                }
            }
            Fields::Named(named) => {
                // The variant's own `rename_all` renames its fields; the enum's
                // `rename_all_fields` those of every variant.
                let rule = attrs
                    .rename_all
                    .as_deref()
                    .or(container.rename_all_fields.as_deref());
                let fields = read_fields(
                    named,
                    &format!("{name}::{ident}"),
                    rule,
                    attrs.may_be_absent,
                    variant.span(),
                )?;
                VariantData::Struct(fields)
            }
        };
        match (&tagging, &data) {
            (Tagging::Internal { .. }, VariantData::Tuple(_)) => {
                return Err(Error::new(
                    variant.span(),
                    format!(
                        "{what}: an enum tagged with `tag` alone cannot hold a tuple variant \
                         (serde writes the name beside the fields); add `content` or name them"
                    ),
                ))
            }
            (Tagging::Internal { .. }, VariantData::Newtype(shape))
                if !matches!(shape, Shape::Named(_) | Shape::Map(_)) =>
            {
                return Err(Error::new(
                    variant.span(),
                    format!(
                        "{what}: an enum tagged with `tag` alone writes the name beside the \
                         variant's fields, so the value it holds must be a struct; add \
                         `content` to send any value"
                    ),
                ))
            }
            _ => {}
        }
        if let (Tagging::Internal { tag }, VariantData::Struct(fields)) = (&tagging, &data) {
            if let Some(clash) = fields.iter().find(|f| f.wire == *tag) {
                return Err(Error::new(
                    variant.span(),
                    format!(
                        "{what}: the field `{}` is `{tag}` on the wire, the enum's tag",
                        clash.ident
                    ),
                ));
            }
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
            data,
        });
    }
    Ok(TypeDef::Enum(EnumDef {
        name,
        docs: docs(&item.attrs),
        variants,
        tagging,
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
        assert!(e.is_plain());
        let TypeDef::Enum(e) =
            one(r#"#[serde(rename_all = "SCREAMING-KEBAB-CASE")] enum S { NotCharging }"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(e.variants[0].wire, "NOT-CHARGING");
    }

    /// Milestone 881: variants carrying data, each kind, and the three ways `serde` tags them.
    #[test]
    fn variants_carrying_data_are_read_with_their_tagging() {
        let TypeDef::Enum(e) = one(
            r#"#[serde(rename_all = "snake_case", rename_all_fields = "camelCase")]
            enum Shape { Point, Circle(f64), Pair(i32, #[serde(with = "serde_bytes")] Vec<u8>),
                Rect { width_px: u16, #[serde(default)] label: Option<String> },
                #[serde(rename_all = "UPPERCASE")] Named { inner_name: String } }"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(e.tagging, Tagging::External);
        assert!(!e.is_plain());
        assert_eq!(e.variants[0].data, VariantData::Unit);
        assert_eq!(e.variants[1].data, VariantData::Newtype(Shape::Float));
        assert_eq!(
            e.variants[2].data,
            VariantData::Tuple(vec![Shape::Int, Shape::Bytes])
        );
        let VariantData::Struct(fields) = &e.variants[3].data else {
            panic!()
        };
        assert_eq!(e.variants[3].wire, "rect");
        assert_eq!(fields[0].wire, "widthPx");
        assert!(fields[1].may_be_absent && !fields[0].may_be_absent);
        // The variant's own rule wins over the enum's for its fields.
        let VariantData::Struct(fields) = &e.variants[4].data else {
            panic!()
        };
        assert_eq!(fields[0].wire, "INNER_NAME");

        let TypeDef::Enum(e) =
            one(r#"#[serde(tag = "kind")] enum Event { Start, Moved { x: f64 }, Wrapped(Point) }"#)
                .unwrap()
        else {
            panic!()
        };
        assert_eq!(e.tagging, Tagging::Internal { tag: "kind".into() });
        let TypeDef::Enum(e) = one(
            r#"#[serde(tag = "t", content = "c")] enum Msg { Ping, Text(String), Two(u8, u8) }"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            e.tagging,
            Tagging::Adjacent {
                tag: "t".into(),
                content: "c".into()
            }
        );
        // A plain enum tagged with `tag` is not plain on the wire: a map.
        let TypeDef::Enum(e) = one(r#"#[serde(tag = "t")] enum K { A, B }"#).unwrap() else {
            panic!()
        };
        assert!(!e.is_plain());
    }

    /// Milestone 885: an untagged enum is read with its variants in order.
    #[test]
    fn an_untagged_enum_is_read() {
        let TypeDef::Enum(e) =
            one(r#"#[serde(untagged)] enum V { Nothing, Number(f64), Pair(i32, i32) }"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(e.tagging, Tagging::Untagged);
        assert!(!e.is_plain());
        let names: Vec<&str> = e.variants.iter().map(|v| v.ident.as_str()).collect();
        assert_eq!(names, ["Nothing", "Number", "Pair"]);
    }

    #[test]
    fn a_flattened_field_is_read() {
        let TypeDef::Struct(s) = one(r#"struct Page { title: String,
            #[serde(flatten)] meta: Meta,
            #[serde(flatten)] rest: std::collections::HashMap<String, String> }"#)
        .unwrap() else {
            panic!()
        };
        assert!(!s.fields[0].flatten && s.fields[1].flatten && s.fields[2].flatten);
        assert_eq!(s.fields[1].shape, Shape::Named("Meta".into()));
    }

    #[test]
    fn what_the_other_sides_cannot_follow_is_named() {
        for (source, wanted) in [
            (
                r#"#[serde(untagged, tag = "t")] enum E { A(u8) }"#,
                "`untagged` writes no tag",
            ),
            (
                r#"enum E { A(u8), #[serde(untagged)] B(String) }"#,
                "an untagged variant among tagged ones",
            ),
            (
                r#"#[serde(tag = "type")] enum E { A(u8, u8) }"#,
                "cannot hold a tuple variant",
            ),
            (
                r#"#[serde(tag = "type")] enum E { A(u8) }"#,
                "must be a struct",
            ),
            (
                r#"#[serde(tag = "type")] enum E { A { r#type: u8 } }"#,
                "the enum's tag",
            ),
            (r#"#[serde(content = "c")] enum E { A }"#, "goes with `tag`"),
            (
                r#"#[serde(tag = "k", content = "k")] enum E { A }"#,
                "one key",
            ),
            ("enum E { A() }", "empty tuple"),
            ("struct P(f64, f64);", "tuple struct"),
            ("struct G<T> { t: T }", "generic"),
            (
                "struct F { #[serde(flatten)] inner: Vec<u8> }",
                "`F::inner`: `flatten`",
            ),
            (
                "struct F { #[serde(flatten)] a: std::collections::HashMap<String, u8>, \
                 #[serde(flatten)] b: std::collections::BTreeMap<String, u8> }",
                "flattens two maps",
            ),
            (r#"#[serde(tag = "t")] struct S { a: u8 }"#, "for an enum"),
            ("struct W { big: u128 }", "`W::big`: `u128`"),
            (
                r#"struct B { #[serde(with = "hex")] raw: Vec<u8> }"#,
                "only `serde_bytes`",
            ),
            (
                r#"#[serde(transparent)] struct T { a: u8 }"#,
                "`#[serde(transparent)]`",
            ),
        ] {
            let error = one(source).unwrap_err();
            assert!(error.contains(wanted), "{source}: {error}");
        }
    }
}
