// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The web side's types, in TypeScript: a declaration file of the handler object's methods and
//! the plugin's types, in a namespace named after the declaration. A script with `// @ts-check`
//! and `/** @type {BatteryApi.Handler} */` on its object is checked against it by an editor or
//! by `tsc --checkJs`. A value arrives as it is on the wire: a struct's keys are its names on
//! the wire, an enum its variant's text.

use std::fmt::Write;

use super::model::Shape;
use super::types::TypeDef;
use super::Model;

fn ty(shape: &Shape) -> String {
    match shape {
        Shape::Unit => "null".into(),
        Shape::Bool => "boolean".into(),
        Shape::Int | Shape::Float => "number".into(),
        // A 64-bit integer arrives as a BigInt past 2^53, and may be sent as one.
        Shape::Long => "number | bigint".into(),
        Shape::Text => "string".into(),
        Shape::Bytes => "Uint8Array".into(),
        Shape::Optional(inner) => format!("{} | null", ty(inner)),
        Shape::List(inner) => format!("Array<{}>", ty(inner)),
        Shape::Map(inner) => format!("Record<string, {}>", ty(inner)),
        Shape::Named(name) => name.clone(),
    }
}

/// A key as an object type writes it: bare when it is an identifier.
fn key(name: &str) -> String {
    let plain = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if plain {
        name.to_string()
    } else {
        quoted(name)
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn jsdoc(out: &mut String, lines: &[String], indent: &str) {
    if lines.is_empty() {
        return;
    }
    let lines = &super::wrapped(lines, 93 - indent.len());
    let escape = |line: &str| line.replace("*/", "*\\/");
    if lines.len() == 1 {
        let _ = writeln!(out, "{indent}/** {} */", escape(&lines[0]));
        return;
    }
    let _ = writeln!(out, "{indent}/**");
    for line in lines {
        if line.is_empty() {
            let _ = writeln!(out, "{indent} *");
        } else {
            let _ = writeln!(out, "{indent} * {}", escape(line));
        }
    }
    let _ = writeln!(out, "{indent} */");
}

/// The declaration file of `model`, for the global object `handler`.
pub(crate) fn generate(model: &Model, handler: &str) -> String {
    let name = model.name();
    let d = &model.declaration;
    let mut out = String::new();
    for line in super::header(model) {
        let _ = writeln!(out, "// {line}");
    }
    out.push('\n');
    let mut lines = d.docs.clone();
    if !lines.is_empty() {
        lines.push(String::new());
    }
    // Lines of their own, never wrapped: the names would move the breaks.
    lines.push("The types of the plugin's web side:".into());
    lines.push(format!("`globalThis.{handler}` is a `{name}.Handler`."));
    jsdoc(&mut out, &lines, "");
    let _ = writeln!(out, "declare namespace {name} {{");
    for def in &model.types {
        match def {
            TypeDef::Struct(s) => {
                jsdoc(&mut out, &s.docs, "  ");
                // A flattened struct's keys are this one's (milestone 881); a flattened map
                // holds any other key.
                let parents: Vec<String> = s
                    .fields
                    .iter()
                    .filter(|f| f.flatten)
                    .filter_map(|f| match &f.shape {
                        Shape::Named(name) => Some(name.clone()),
                        _ => None,
                    })
                    .collect();
                // A struct flattening an enum (milestone 885), itself or through a struct it
                // flattens, is an intersection with the enum's union: a type, not an interface.
                if flattens_enum(model, &s.fields, 0) {
                    let _ = writeln!(
                        out,
                        "  type {} = {};\n",
                        s.name,
                        object_type(model, &[], &s.fields)
                    );
                    continue;
                }
                if parents.is_empty() {
                    let _ = writeln!(out, "  interface {} {{", s.name);
                } else {
                    let _ = writeln!(
                        out,
                        "  interface {} extends {} {{",
                        s.name,
                        parents.join(", ")
                    );
                }
                for f in s.fields.iter().filter(|f| f.flatten) {
                    if let Shape::Map(inner) = &f.shape {
                        jsdoc(&mut out, &f.docs, "    ");
                        let _ = writeln!(
                            out,
                            "    /** Any other key: `{}`, each a `{}`. */\n    [key: string]: unknown;",
                            f.ident,
                            ty(inner)
                        );
                    }
                }
                for f in s.fields.iter().filter(|f| !f.flatten) {
                    jsdoc(&mut out, &f.docs, "    ");
                    let _ = writeln!(
                        out,
                        "    {}{}: {};",
                        key(&f.wire),
                        if f.may_be_absent { "?" } else { "" },
                        ty(&f.shape)
                    );
                }
                let _ = writeln!(out, "  }}\n");
            }
            TypeDef::Enum(e) if !e.is_plain() => {
                jsdoc(&mut out, &e.docs, "  ");
                let _ = writeln!(out, "  type {} =", e.name);
                if e.variants.is_empty() {
                    let _ = writeln!(out, "    never;\n");
                    continue;
                }
                for (i, v) in e.variants.iter().enumerate() {
                    jsdoc(&mut out, &v.docs, "    ");
                    let end = if i + 1 == e.variants.len() { ";" } else { "" };
                    let _ = writeln!(out, "    | {}{end}", variant_type(model, &e.tagging, v));
                }
                out.push('\n');
            }
            TypeDef::Enum(e) => {
                jsdoc(&mut out, &e.docs, "  ");
                let values: Vec<String> = e.variants.iter().map(|v| quoted(&v.wire)).collect();
                let union = if values.is_empty() {
                    "never".to_string()
                } else {
                    values.join(" | ")
                };
                let _ = writeln!(out, "  type {} = {union};\n", e.name);
            }
        }
    }
    let _ = writeln!(
        out,
        "  /** Where an event's values go: every Rust subscriber's. */\n  interface Sink<T> {{\n    success(value: T): void;\n    error(code: string, message: string, details?: unknown): void;\n    end(): void;\n  }}\n"
    );
    let _ = writeln!(
        out,
        "  /** A failure, thrown (or a promise rejected with it): Rust's `PluginError`. */\n  interface Failure {{\n    code: string;\n    message: string;\n    details?: unknown;\n  }}\n"
    );
    let _ = writeln!(
        out,
        "  /** What the plugin's script defines as `globalThis.{handler}`. A method answers a value or a promise of one. */"
    );
    let _ = writeln!(out, "  interface Handler {{");
    for method in &d.methods {
        jsdoc(&mut out, &method.docs, "    ");
        let args = if method.params.is_empty() {
            "args: null".to_string()
        } else {
            let fields: Vec<String> = method
                .params
                .iter()
                .map(|p| format!("{}: {}", key(&p.name.clone()), ty(&p.shape)))
                .collect();
            format!("args: {{ {} }}", fields.join("; "))
        };
        let answer = match method.answer {
            Shape::Unit => "void | null".to_string(),
            ref shape => ty(shape),
        };
        let _ = writeln!(
            out,
            "    {}({args}): {answer} | Promise<{answer}>;",
            key(&method.name.clone())
        );
    }
    if !d.events.is_empty() {
        for event in &d.events {
            let mut lines = event.docs.clone();
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(format!(
                "The first subscriber to `{}` arrived: send to `sink` until the function returned is called.",
                event.name
            ));
            jsdoc(&mut out, &lines, "    ");
            let _ = writeln!(
                out,
                "    listen(event: {}, sink: Sink<{}>): (() => void) | undefined;",
                quoted(&event.name.clone()),
                ty(&event.shape)
            );
        }
        let _ = writeln!(
            out,
            "    /** The last subscriber to `event` left, after the function `listen` returned (if any) was called. */\n    cancel?(event: string): void;"
        );
    }
    let _ = writeln!(out, "  }}");
    let _ = writeln!(
        out,
        "}}
"
    );
    let _ = writeln!(
        out,
        "/** The plugin's web side: an assignment to `globalThis.{handler}` is checked against `{name}.Handler`. */"
    );
    let _ = writeln!(out, "declare var {handler}: {name}.Handler;");
    out
}

/// The object type of `fields` as the wire has them (`{ a: number; b?: string }`), `first`
/// entries before them (a tag), a flattened struct's keys and a flattened map's joined to it.
fn object_type(model: &Model, first: &[String], fields: &[super::types::Field]) -> String {
    let mut entries: Vec<String> = first.to_vec();
    let mut joined = Vec::new();
    for f in fields {
        match (&f.shape, f.flatten) {
            (Shape::Named(name), true) => joined.push(flattened(model, name)),
            (_, true) => joined.push("{ [key: string]: unknown }".to_string()),
            (shape, false) => entries.push(format!(
                "{}{}: {}",
                key(&f.wire),
                if f.may_be_absent { "?" } else { "" },
                ty(shape)
            )),
        }
    }
    let object = if entries.is_empty() {
        "{}".to_string()
    } else {
        format!("{{ {} }}", entries.join("; "))
    };
    if joined.is_empty() {
        object
    } else {
        format!("({object} & {})", joined.join(" & "))
    }
}

/// One variant of an enum whose variants carry data (milestone 881), as the wire has it.
fn variant_type(
    model: &Model,
    tagging: &super::types::Tagging,
    v: &super::types::Variant,
) -> String {
    use super::types::{Tagging, VariantData};
    let wire = quoted(&v.wire);
    let data = || match &v.data {
        VariantData::Unit => "null".to_string(),
        VariantData::Newtype(shape) => ty(shape),
        VariantData::Tuple(shapes) => {
            format!("[{}]", shapes.iter().map(ty).collect::<Vec<_>>().join(", "))
        }
        VariantData::Struct(fields) => object_type(model, &[], fields),
    };
    match tagging {
        Tagging::Untagged => data(),
        Tagging::External if v.data == VariantData::Unit => wire,
        Tagging::External => format!("{{ {}: {} }}", key(&v.wire), data()),
        Tagging::Adjacent { tag, .. } if v.data == VariantData::Unit => {
            format!("{{ {}: {wire} }}", key(tag))
        }
        Tagging::Adjacent { tag, content } => {
            format!("{{ {}: {wire}; {}: {} }}", key(tag), key(content), data())
        }
        Tagging::Internal { tag } => {
            let first = [format!("{}: {wire}", key(tag))];
            match &v.data {
                VariantData::Struct(fields) => object_type(model, &first, fields),
                VariantData::Newtype(shape) => format!("({{ {} }} & {})", first[0], ty(shape)),
                _ => format!("{{ {} }}", first[0]),
            }
        }
    }
}

/// Whether `fields` flatten an enum, themselves or through a struct they flatten.
fn flattens_enum(model: &Model, fields: &[super::types::Field], depth: usize) -> bool {
    fields.iter().filter(|f| f.flatten).any(|f| match &f.shape {
        Shape::Named(name) => match model.type_def(name) {
            Some(TypeDef::Enum(_)) => true,
            Some(TypeDef::Struct(s)) if depth < 16 => flattens_enum(model, &s.fields, depth + 1),
            _ => false,
        },
        _ => false,
    })
}

/// The type `name` lends to a map that flattens it: a struct its own; an enum tagged the default
/// way (milestone 885) its variants as entries of the map, a unit variant's holding null; an enum
/// tagged with `tag` its own forms, which are maps already.
fn flattened(model: &Model, name: &str) -> String {
    use super::types::{Tagging, VariantData};
    match model.type_def(name) {
        Some(TypeDef::Enum(e)) if e.tagging == Tagging::External => {
            let forms: Vec<String> = e
                .variants
                .iter()
                .map(|v| match &v.data {
                    VariantData::Unit => format!("{{ {}: null }}", key(&v.wire)),
                    _ => variant_type(model, &e.tagging, v),
                })
                .collect();
            if forms.is_empty() {
                "never".to_string()
            } else {
                format!("({})", forms.join(" | "))
            }
        }
        _ => name.to_string(),
    }
}
