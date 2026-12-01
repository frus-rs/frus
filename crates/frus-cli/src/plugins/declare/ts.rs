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
                let _ = writeln!(out, "  interface {} {{", s.name);
                for f in &s.fields {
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
