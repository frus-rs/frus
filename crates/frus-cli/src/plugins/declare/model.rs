// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A plugin's declaration (milestone 864): the `#[frus::plugin]` trait read into methods,
//! events and the shapes of their values.
//!
//! One file, two copies: `frus-macros/src/plugin_declaration.rs` (the macro generates the Rust
//! side from it) and `frus-cli/src/plugins/declare/model.rs` (`frus plugins stubs` generates
//! the Java, Swift and TypeScript from it). A published crate holds only its own directory,
//! so the file is copied; a test of frus-cli checks the copies are the same, and the two
//! sides can never read a declaration differently.

// Each crate uses its part: the macro the Rust types as written, the CLI the shapes and names.
#![allow(dead_code)]

use syn::ext::IdentExt;
use syn::spanned::Spanned;
use syn::{
    Attribute, Error, FnArg, GenericArgument, Ident, ItemTrait, Lit, Pat, PathArguments,
    ReturnType, TraitItem, Type,
};

/// The declaration: a trait whose functions are the plugin's methods and events.
pub struct Declaration {
    /// The trait's name: `BatteryApi`.
    pub ident: Ident,
    /// Its documentation, one entry per line.
    pub docs: Vec<String>,
    /// The calls, in the order declared.
    pub methods: Vec<Method>,
    /// The event streams, in the order declared.
    pub events: Vec<Event>,
}

/// A call: `async fn set_level(level: f64) -> Battery;`.
pub struct Method {
    /// The function's name, as written (`r#type` stays raw for Rust).
    pub ident: Ident,
    /// The name on the wire, and the base of every other language's: `type` for `r#type`.
    pub name: String,
    pub docs: Vec<String>,
    pub params: Vec<Param>,
    /// The answer's type as written; `None` for `()`.
    pub output: Option<Type>,
    /// The answer's shape.
    pub answer: Shape,
}

/// One parameter of a method: sent in a map keyed by its name.
pub struct Param {
    pub ident: Ident,
    /// The key on the wire: the name without `r#`.
    pub name: String,
    pub ty: Type,
    pub shape: Shape,
}

/// An event stream: `#[event] fn changed() -> Battery;`.
pub struct Event {
    /// The function's name, as written.
    pub ident: Ident,
    /// The event's name on the wire, without `r#`.
    pub name: String,
    pub docs: Vec<String>,
    /// The type of each value, as written.
    pub ty: Type,
    pub shape: Shape,
}

/// What a value is, in terms every platform's language has.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    /// `()`: nothing (null).
    Unit,
    Bool,
    /// An integer of up to 32 bits: a plain number everywhere.
    Int,
    /// `i64`, `u64`, `isize`, `usize`: a number, or a `BigInt` in a browser past 2^53.
    Long,
    /// `f32`, `f64`.
    Float,
    /// `String`, `char`.
    Text,
    /// `serde_bytes::ByteBuf`, or a `Vec<u8>` field with `#[serde(with = "serde_bytes")]`.
    Bytes,
    /// `Option<T>`: the value or null.
    Optional(Box<Shape>),
    /// `Vec<T>`, `VecDeque<T>`, `[T; N]`, `HashSet<T>`, `BTreeSet<T>`.
    List(Box<Shape>),
    /// `HashMap<String, T>`, `BTreeMap<String, T>`: a map keyed by text.
    Map(Box<Shape>),
    /// A struct or an enum of the plugin's, by its name.
    Named(String),
}

impl Shape {
    /// The shape of `ty`, or an error naming what has no native shape.
    pub fn of(ty: &Type) -> Result<Shape, Error> {
        match ty {
            Type::Tuple(tuple) if tuple.elems.is_empty() => Ok(Shape::Unit),
            Type::Tuple(_) => Err(Error::new(
                ty.span(),
                "a tuple has no native shape on the other side; declare a struct with named \
                 fields",
            )),
            Type::Paren(inner) => Shape::of(&inner.elem),
            Type::Group(inner) => Shape::of(&inner.elem),
            Type::Array(array) => Ok(Shape::List(Box::new(Shape::of(&array.elem)?))),
            Type::Reference(_) => Err(Error::new(
                ty.span(),
                "a declaration takes owned values: `String` for `&str`, `Vec<T>` for `&[T]`",
            )),
            Type::Path(path) if path.qself.is_none() => {
                let last = path
                    .path
                    .segments
                    .last()
                    .ok_or_else(|| Error::new(ty.span(), "an empty type"))?;
                let name = last.ident.to_string();
                let args: Vec<&Type> = match &last.arguments {
                    PathArguments::None => Vec::new(),
                    PathArguments::AngleBracketed(angle) => angle
                        .args
                        .iter()
                        .map(|arg| match arg {
                            GenericArgument::Type(t) => Ok(t),
                            _ => Err(Error::new(
                                arg.span(),
                                "only type arguments are understood here",
                            )),
                        })
                        .collect::<Result<_, _>>()?,
                    PathArguments::Parenthesized(_) => {
                        return Err(Error::new(ty.span(), "a function type has no native shape"))
                    }
                };
                let one = |args: &[&Type]| -> Result<Shape, Error> {
                    match args {
                        [only] => Shape::of(only),
                        _ => Err(Error::new(
                            ty.span(),
                            format!("`{name}` takes one type argument here"),
                        )),
                    }
                };
                match name.as_str() {
                    "bool" => Ok(Shape::Bool),
                    "i8" | "i16" | "i32" | "u8" | "u16" | "u32" => Ok(Shape::Int),
                    "i64" | "u64" | "isize" | "usize" => Ok(Shape::Long),
                    "i128" | "u128" => Err(Error::new(
                        ty.span(),
                        format!(
                            "`{name}` does not fit the 64-bit integers every platform has; \
                             send it as a `String`"
                        ),
                    )),
                    "f32" | "f64" => Ok(Shape::Float),
                    "String" | "char" => Ok(Shape::Text),
                    "str" => Err(Error::new(
                        ty.span(),
                        "a declaration takes owned values: `String` for `&str`",
                    )),
                    "ByteBuf" => Ok(Shape::Bytes),
                    "Option" => Ok(Shape::Optional(Box::new(one(&args)?))),
                    "Vec" | "VecDeque" | "HashSet" | "BTreeSet" => {
                        Ok(Shape::List(Box::new(one(&args)?)))
                    }
                    "Box" => one(&args),
                    "HashMap" | "BTreeMap" => match args.as_slice() {
                        [key, value] => {
                            if Shape::of(key)? != Shape::Text {
                                return Err(Error::new(
                                    key.span(),
                                    "a map's keys must be `String`: an object or a dictionary \
                                     on the other side is keyed by text",
                                ));
                            }
                            Ok(Shape::Map(Box::new(Shape::of(value)?)))
                        }
                        _ => Err(Error::new(ty.span(), format!("`{name}` takes two types"))),
                    },
                    "Result" => Err(Error::new(
                        ty.span(),
                        "a method answers its value; a failure is a `PluginError`, which every \
                         call can answer: declare `-> T`, not `-> Result<T, _>`",
                    )),
                    "Self" => Err(Error::new(ty.span(), "`Self` has no meaning here")),
                    _ if !args.is_empty() => Err(Error::new(
                        ty.span(),
                        format!(
                            "`{name}<..>`: a generic type has no native shape; declare a struct \
                             of its own"
                        ),
                    )),
                    _ => Ok(Shape::Named(name)),
                }
            }
            _ => Err(Error::new(ty.span(), "this type has no native shape")),
        }
    }
}

/// The lines of the `///` comments among `attrs`.
pub fn docs(attrs: &[Attribute]) -> Vec<String> {
    let mut lines = Vec::new();
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let syn::Meta::NameValue(pair) = &attr.meta {
            if let syn::Expr::Lit(expr) = &pair.value {
                if let Lit::Str(text) = &expr.lit {
                    for line in text.value().lines() {
                        lines.push(line.strip_prefix(' ').unwrap_or(line).to_string());
                    }
                }
            }
        }
    }
    lines
}

/// Whether `attrs` hold `#[event]`.
fn is_event(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("event"))
}

/// Refuses any attribute but `///` comments (and `#[event]` where `event` is allowed): a
/// `#[cfg]` or `#[deprecated]` would hold for the Rust side only, and the other sides would
/// still have the function. A plugin gates a call in its side's code, not in the declaration.
fn plain(attrs: &[Attribute], event: bool, what: &str) -> Result<(), Error> {
    for attr in attrs {
        let last = attr.path().segments.last().map(|s| s.ident.to_string());
        // `#[frus::plugin]` itself, which the CLI reads with the trait.
        let marker = !event && last.as_deref() == Some("plugin");
        if marker || attr.path().is_ident("doc") || (event && attr.path().is_ident("event")) {
            continue;
        }
        let name = attr
            .path()
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
        return Err(Error::new(
            attr.span(),
            format!(
                "`#[{name}]` on {what}: a declaration takes `///` comments only (and `#[event]` \
                 on a function), since every platform's side must have what it declares"
            ),
        ));
    }
    Ok(())
}

/// The name of the answer's parameter for `params` (their names as the target language
/// spells them, through `spell`): `answer`, unless a parameter has it.
pub fn answer_param(params: &[Param], spell: impl Fn(&str) -> String) -> String {
    let taken: Vec<String> = params.iter().map(|p| spell(&p.name)).collect();
    let mut candidate = "answer".to_string();
    let mut n = 0;
    while taken.contains(&spell(&candidate)) {
        n += 1;
        candidate = format!("frus_answer_{n}");
    }
    spell(&candidate)
}

impl Declaration {
    /// Reads `item`, or the first mistake in it.
    pub fn read(item: &ItemTrait) -> Result<Declaration, Error> {
        if !item.generics.params.is_empty() || item.generics.where_clause.is_some() {
            return Err(Error::new(
                item.generics.span(),
                "a plugin's declaration takes no generics",
            ));
        }
        plain(&item.attrs, false, "the declaration")?;
        if !item.supertraits.is_empty() {
            return Err(Error::new(
                item.supertraits.span(),
                "a plugin's declaration has no supertraits: it is a list of calls and events",
            ));
        }
        let mut declaration = Declaration {
            ident: item.ident.clone(),
            docs: docs(&item.attrs),
            methods: Vec::new(),
            events: Vec::new(),
        };
        let mut names: Vec<String> = Vec::new();
        for entry in &item.items {
            let TraitItem::Fn(function) = entry else {
                return Err(Error::new(
                    entry.span(),
                    "a plugin's declaration holds functions only: `async fn` for a call, \
                     `#[event] fn` for an event stream",
                ));
            };
            let sig = &function.sig;
            plain(&function.attrs, true, &format!("`{}`", sig.ident.unraw()))?;
            if function.default.is_some() {
                return Err(Error::new(
                    function.span(),
                    "a declared function has no body: each platform's side answers it",
                ));
            }
            if !sig.generics.params.is_empty() || sig.generics.where_clause.is_some() {
                return Err(Error::new(
                    sig.generics.span(),
                    "a declared function takes no generics",
                ));
            }
            let name = sig.ident.unraw().to_string();
            if name == "into_handler" {
                return Err(Error::new(
                    sig.ident.span(),
                    "`into_handler` is the name the generated side trait uses",
                ));
            }
            let mut params = Vec::new();
            for input in &sig.inputs {
                match input {
                    FnArg::Receiver(receiver) => {
                        return Err(Error::new(
                            receiver.span(),
                            format!(
                                "a declared function takes no `self`: the application calls it \
                                 as `{name}(..)`"
                            ),
                        ))
                    }
                    FnArg::Typed(typed) => {
                        let Pat::Ident(pat) = &*typed.pat else {
                            return Err(Error::new(
                                typed.pat.span(),
                                "a parameter is a plain name: it names the argument on the wire",
                            ));
                        };
                        params.push(Param {
                            ident: pat.ident.clone(),
                            name: pat.ident.unraw().to_string(),
                            ty: (*typed.ty).clone(),
                            shape: Shape::of(&typed.ty)?,
                        });
                    }
                }
            }
            let output = match &sig.output {
                ReturnType::Default => None,
                ReturnType::Type(_, ty) => Some((**ty).clone()),
            };
            if is_event(&function.attrs) {
                if sig.asyncness.is_some() {
                    return Err(Error::new(
                        sig.asyncness.span(),
                        "an event is a stream, not a call: `#[event] fn`, without `async`",
                    ));
                }
                if !params.is_empty() {
                    return Err(Error::new(
                        sig.inputs.span(),
                        "an event takes no parameters: its side is told only its name",
                    ));
                }
                let Some(ty) = output else {
                    return Err(Error::new(
                        sig.ident.span(),
                        "an event declares the type of its values: `-> T`",
                    ));
                };
                let shape = Shape::of(&ty)?;
                for generated in [format!("listen_{name}"), format!("cancel_{name}")] {
                    names.push(generated);
                }
                names.push(name.clone());
                declaration.events.push(Event {
                    ident: sig.ident.clone(),
                    name: name.clone(),
                    docs: docs(&function.attrs),
                    ty,
                    shape,
                });
            } else {
                if sig.asyncness.is_none() {
                    return Err(Error::new(
                        sig.ident.span(),
                        "a call is `async fn`, an event stream `#[event] fn`",
                    ));
                }
                let answer = match &output {
                    Some(ty) => Shape::of(ty)?,
                    None => Shape::Unit,
                };
                names.push(name.clone());
                declaration.methods.push(Method {
                    ident: sig.ident.clone(),
                    name: name.clone(),
                    docs: docs(&function.attrs),
                    params,
                    output: output.filter(|ty| !matches!(ty, Type::Tuple(t) if t.elems.is_empty())),
                    answer,
                });
            }
            let mut seen = names.clone();
            seen.sort();
            if let Some(pair) = seen.windows(2).find(|pair| pair[0] == pair[1]) {
                return Err(Error::new(
                    sig.ident.span(),
                    format!(
                        "`{}` is declared twice (an event `e` also takes the names `listen_e` \
                         and `cancel_e`)",
                        pair[0]
                    ),
                ));
            }
        }
        if declaration.methods.is_empty() && declaration.events.is_empty() {
            return Err(Error::new(
                item.ident.span(),
                "a plugin's declaration needs at least one `async fn` or `#[event] fn`",
            ));
        }
        Ok(declaration)
    }

    /// The names of the plugin's types the declaration uses, each once, in order of use.
    pub fn named(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut shapes: Vec<&Shape> = Vec::new();
        for method in &self.methods {
            shapes.extend(method.params.iter().map(|p| &p.shape));
            shapes.push(&method.answer);
        }
        shapes.extend(self.events.iter().map(|e| &e.shape));
        for shape in shapes {
            collect_named(shape, &mut names);
        }
        names
    }
}

/// Adds the names `shape` uses to `names`, each once.
pub fn collect_named(shape: &Shape, names: &mut Vec<String>) {
    match shape {
        Shape::Optional(inner) | Shape::List(inner) | Shape::Map(inner) => {
            collect_named(inner, names)
        }
        Shape::Named(name) if !names.contains(name) => names.push(name.clone()),
        _ => {}
    }
}

/// `snake_case` (or any Rust name) as `lowerCamelCase`: `set_level` → `setLevel`.
pub fn lower_camel(name: &str) -> String {
    let upper = upper_camel(name);
    let mut chars = upper.chars();
    match chars.next() {
        Some(first) => first.to_ascii_lowercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// `snake_case` as `UpperCamelCase`: `battery_changes` → `BatteryChanges`.
pub fn upper_camel(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}
