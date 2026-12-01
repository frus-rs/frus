// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The iOS and macOS side's typed base, in Swift: a protocol named after the declaration, the
//! plugin's types nested in the handler class, and that class's conformance to
//! `FrusPluginHandler` (decoding each call and dispatching it by name) and to the protocol, so
//! the compiler checks the class has every method.

use std::fmt::Write;

use super::model::{lower_camel, upper_camel, Shape};
use super::types::TypeDef;
use super::Model;

const KEYWORDS: &[&str] = &[
    "associatedtype",
    "class",
    "deinit",
    "enum",
    "extension",
    "fileprivate",
    "func",
    "import",
    "init",
    "inout",
    "internal",
    "let",
    "open",
    "operator",
    "private",
    "protocol",
    "public",
    "rethrows",
    "static",
    "struct",
    "subscript",
    "typealias",
    "var",
    "break",
    "case",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "fallthrough",
    "for",
    "guard",
    "if",
    "in",
    "repeat",
    "return",
    "switch",
    "where",
    "while",
    "as",
    "Any",
    "catch",
    "false",
    "is",
    "nil",
    "super",
    "self",
    "Self",
    "throw",
    "throws",
    "true",
    "try",
];

/// A Rust name as a Swift identifier: `set_level` → `setLevel`, a keyword in backquotes.
pub(crate) fn ident(name: &str) -> String {
    let camel = lower_camel(name);
    if KEYWORDS.contains(&camel.as_str()) {
        format!("`{camel}`")
    } else {
        camel
    }
}

/// A Swift string literal.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The Swift type of `shape`; the plugin's types qualified by the handler class when `owner`
/// is given.
fn ty(shape: &Shape, owner: &str) -> String {
    match shape {
        Shape::Unit => "Void".into(),
        Shape::Bool => "Bool".into(),
        Shape::Int | Shape::Long => "Int".into(),
        Shape::Float => "Double".into(),
        Shape::Text => "String".into(),
        Shape::Bytes => "Data".into(),
        Shape::Optional(inner) => format!("{}?", ty(inner, owner)),
        Shape::List(inner) => format!("[{}]", ty(inner, owner)),
        Shape::Map(inner) => format!("[String: {}]", ty(inner, owner)),
        Shape::Named(name) if owner.is_empty() => name.clone(),
        Shape::Named(name) => format!("{owner}.{name}"),
    }
}

fn mangle(shape: &Shape) -> String {
    match shape {
        Shape::Unit => "Unit".into(),
        Shape::Bool => "Bool".into(),
        Shape::Int => "Int".into(),
        Shape::Long => "Int64".into(),
        Shape::Float => "Double".into(),
        Shape::Text => "String".into(),
        Shape::Bytes => "Data".into(),
        Shape::Optional(inner) => format!("Opt{}", mangle(inner)),
        Shape::List(inner) => format!("List{}", mangle(inner)),
        Shape::Map(inner) => format!("Map{}", mangle(inner)),
        Shape::Named(name) => name.clone(),
    }
}

/// `expr` as what the codec takes (an `Any`).
fn encode(shape: &Shape, expr: &str) -> String {
    match shape {
        Shape::Unit => "NSNull()".into(),
        Shape::Bool | Shape::Int | Shape::Long | Shape::Float | Shape::Text | Shape::Bytes => {
            expr.into()
        }
        _ => format!("Self.frusEncode{}({expr})", mangle(shape)),
    }
}

/// A decoded `expr` read as `shape`; throws, so written after `try`.
fn decode(shape: &Shape, expr: &str, at: &str) -> String {
    match shape {
        Shape::Unit => "()".into(),
        Shape::Bool => format!("FrusPluginValues.bool({expr}, {at})"),
        Shape::Int | Shape::Long => format!("FrusPluginValues.int({expr}, {at})"),
        Shape::Float => format!("FrusPluginValues.double({expr}, {at})"),
        Shape::Text => format!("FrusPluginValues.string({expr}, {at})"),
        Shape::Bytes => format!("FrusPluginValues.data({expr}, {at})"),
        _ => format!("Self.frusDecode{}({expr}, {at})", mangle(shape)),
    }
}

fn docs(out: &mut String, lines: &[String], indent: &str) {
    for line in super::wrapped(lines, 92 - indent.len()) {
        if line.is_empty() {
            let _ = writeln!(out, "{indent}///");
        } else {
            let _ = writeln!(out, "{indent}/// {line}");
        }
    }
}

/// The Swift file of `model`, for the handler class `handler`.
pub(crate) fn generate(model: &Model, handler: &str) -> String {
    let name = model.name();
    let d = &model.declaration;
    let mut out = String::new();
    for line in super::header(model) {
        let _ = writeln!(out, "// {line}");
    }
    out.push('\n');
    let _ = writeln!(out, "import Foundation\n");

    // The protocol the handler conforms to.
    let mut lines = d.docs.clone();
    if !lines.is_empty() {
        lines.push(String::new());
    }
    // Lines of their own, never wrapped: the handler's name would move the breaks.
    lines.push(format!("What `{handler}` writes."));
    lines.push(
        "Each call arrives with its arguments and an answer, each event's start and stop.".into(),
    );
    lines.push(
        "Every method runs on the main thread; an answer is given once, from any thread.".into(),
    );
    docs(&mut out, &lines, "");
    let _ = writeln!(out, "protocol {name}: AnyObject {{");
    for method in &d.methods {
        docs(&mut out, &method.docs, "    ");
        let mut params: Vec<String> = method
            .params
            .iter()
            .map(|p| format!("{}: {}", ident(&p.name.clone()), ty(&p.shape, handler)))
            .collect();
        params.push(format!(
            "{}: FrusAnswer<{}>",
            super::model::answer_param(&method.params, ident),
            ty(&method.answer, handler)
        ));
        let _ = writeln!(
            out,
            "    func {}({})",
            ident(&method.name.clone()),
            params.join(", ")
        );
    }
    for event in &d.events {
        let wire = event.name.clone();
        let camel = upper_camel(&wire);
        let mut lines = event.docs.clone();
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!(
            "The first subscriber to `{wire}` arrived: send its values to `events` until \
             `cancel{camel}()`."
        ));
        docs(&mut out, &lines, "    ");
        let _ = writeln!(
            out,
            "    func listen{camel}(events: FrusEmitter<{}>)",
            ty(&event.shape, handler)
        );
        let _ = writeln!(
            out,
            "    /// The last subscriber to `{wire}` left: stop sending. Does nothing unless written."
        );
        let _ = writeln!(out, "    func cancel{camel}()");
    }
    let _ = writeln!(out, "}}\n");
    if !d.events.is_empty() {
        let _ = writeln!(out, "extension {name} {{");
        for event in &d.events {
            let _ = writeln!(
                out,
                "    func cancel{}() {{}}",
                upper_camel(&event.name.clone())
            );
        }
        let _ = writeln!(out, "}}\n");
    }

    // The plugin's types, and the converters, nested in the handler class.
    let _ = writeln!(out, "extension {handler} {{");
    for def in &model.types {
        match def {
            TypeDef::Struct(s) => {
                docs(&mut out, &s.docs, "    ");
                let _ = writeln!(out, "    struct {} {{", s.name);
                for f in &s.fields {
                    docs(&mut out, &f.docs, "        ");
                    let _ = writeln!(out, "        var {}: {}", ident(&f.ident), ty(&f.shape, ""));
                }
                let _ = writeln!(out, "    }}\n");
            }
            TypeDef::Enum(e) => {
                docs(&mut out, &e.docs, "    ");
                let _ = writeln!(out, "    enum {}: String {{", e.name);
                for v in &e.variants {
                    docs(&mut out, &v.docs, "        ");
                    let _ = writeln!(
                        out,
                        "        case {} = {}",
                        ident(&lower_camel_variant(&v.ident)),
                        quoted(&v.wire)
                    );
                }
                let _ = writeln!(out, "    }}\n");
            }
        }
    }
    for shape in model.shapes() {
        converters(&mut out, model, &shape);
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    let _ = writeln!(out, "}}\n");

    // The dispatch.
    let _ = writeln!(out, "extension {handler}: FrusPluginHandler {{");
    let _ = writeln!(
        out,
        "    func handle(_ frus_call: FrusPluginCall, result frus_result: FrusPluginResult) {{"
    );
    let _ = writeln!(out, "        switch frus_call.method {{");
    for method in &d.methods {
        let wire = method.name.clone();
        let _ = writeln!(out, "        case {}:", quoted(&wire));
        let mut args = Vec::new();
        if !method.params.is_empty() {
            for p in &method.params {
                let _ = writeln!(
                    out,
                    "            let {}: {}",
                    ident(&p.name.clone()),
                    ty(&p.shape, "")
                );
            }
            let _ = writeln!(out, "            do {{");
            for p in &method.params {
                let arg = p.name.clone();
                let _ = writeln!(
                    out,
                    "                {} = try {}",
                    ident(&arg),
                    decode(
                        &p.shape,
                        &format!(
                            "FrusPluginValues.arg(frus_call.arguments, {})",
                            quoted(&arg)
                        ),
                        &quoted(&format!("the argument `{arg}` of `{wire}`"))
                    )
                );
            }
            let _ = writeln!(out, "            }} catch {{");
            let _ = writeln!(
                out,
                "                frus_result.error(code: \"codec\", message: \"\\(error)\", details: nil)"
            );
            let _ = writeln!(out, "                return");
            let _ = writeln!(out, "            }}");
            for p in &method.params {
                let id = ident(&p.name.clone());
                args.push(format!("{}: {id}", id.trim_matches('`')));
            }
        }
        let answer_ty = ty(&method.answer, "");
        args.push(format!(
            "{}: FrusAnswer<{answer_ty}>(frus_result) {{ {} }}",
            super::model::answer_param(&method.params, ident).trim_matches('`'),
            encoder(&method.answer, handler)
        ));
        let _ = writeln!(out, "            {}({})", ident(&wire), args.join(", "));
    }
    let _ = writeln!(out, "        default:");
    let _ = writeln!(out, "            frus_result.notImplemented()");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "    }}");
    if !d.events.is_empty() {
        let _ = writeln!(
            out,
            "\n    func listen(_ frus_event: String, sink frus_sink: FrusPluginEventSink) {{"
        );
        let _ = writeln!(out, "        switch frus_event {{");
        for event in &d.events {
            let wire = event.name.clone();
            let item = ty(&event.shape, "");
            let encoder = encoder(&event.shape, handler);
            let _ = writeln!(out, "        case {}:", quoted(&wire));
            let _ = writeln!(
                out,
                "            listen{}(events: FrusEmitter<{item}>(frus_sink) {{ {encoder} }})",
                upper_camel(&wire)
            );
        }
        let _ = writeln!(out, "        default:");
        let _ = writeln!(
            out,
            "            frus_sink.error(code: \"unimplemented\", message: \"no event \\(frus_event)\", details: nil)"
        );
        let _ = writeln!(out, "            frus_sink.endOfStream()");
        let _ = writeln!(out, "        }}");
        let _ = writeln!(out, "    }}\n");
        let _ = writeln!(out, "    func cancel(_ frus_event: String) {{");
        let _ = writeln!(out, "        switch frus_event {{");
        for event in &d.events {
            let wire = event.name.clone();
            let _ = writeln!(out, "        case {}:", quoted(&wire));
            let _ = writeln!(out, "            cancel{}()", upper_camel(&wire));
        }
        let _ = writeln!(out, "        default:");
        let _ = writeln!(out, "            break");
        let _ = writeln!(out, "        }}");
        let _ = writeln!(out, "    }}");
    }
    let _ = writeln!(out, "}}\n");
    let _ = writeln!(out, "extension {handler}: {name} {{}}");
    out
}

/// The body of the closure encoding a value of `shape`, from an instance method of `handler`.
fn encoder(shape: &Shape, handler: &str) -> String {
    match shape {
        Shape::Unit => "_ in NSNull()".to_string(),
        Shape::Bool | Shape::Int | Shape::Long | Shape::Float | Shape::Text | Shape::Bytes => {
            "$0".to_string()
        }
        // Named through the class: the closure outlives the call, `Self` reads the same.
        shape => format!("{handler}.frusEncode{}($0)", mangle(shape)),
    }
}

/// A variant's name as a Swift case: `NotCharging` → `notCharging`.
pub(crate) fn lower_camel_variant(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_ascii_lowercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// What a field of `shape` the Rust side left out reads as (`#[serde(default)]`,
/// `skip_serializing_if`): the type's default; `None` for an enum, which has none.
fn absent(model: &Model, shape: &Shape) -> Option<String> {
    Some(match shape {
        Shape::Unit | Shape::Optional(_) => "nil".into(),
        Shape::Bool => "false".into(),
        Shape::Int | Shape::Long => "0".into(),
        Shape::Float => "0.0".into(),
        Shape::Text => "\"\"".into(),
        Shape::Bytes => "Data()".into(),
        Shape::List(_) => "[]".into(),
        Shape::Map(_) => "[:]".into(),
        Shape::Named(name) => match model.type_def(name)? {
            TypeDef::Struct(_) => format!("Self.frusDecode{}([String: Any](), at)", mangle(shape)),
            TypeDef::Enum(_) => return None,
        },
    })
}

/// `frusEncodeX` and `frusDecodeX` for one shape that needs them, as static functions of the
/// handler class.
fn converters(out: &mut String, model: &Model, shape: &Shape) {
    let m = mangle(shape);
    let t = ty(shape, "");
    match shape {
        Shape::Optional(inner) => {
            let _ = writeln!(
                out,
                "    static func frusEncode{m}(_ value: {t}) -> Any {{\n        guard let value = value else {{ return NSNull() }}\n        return {}\n    }}\n",
                encode(inner, "value")
            );
            let _ = writeln!(
                out,
                "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {t} {{\n        if FrusPluginValues.isNull(value) {{ return nil }}\n        return try {}\n    }}\n",
                decode(inner, "value", "at")
            );
        }
        Shape::List(inner) => {
            let _ = writeln!(
                out,
                "    static func frusEncode{m}(_ value: {t}) -> Any {{\n        value.map {{ item -> Any in {} }}\n    }}\n",
                encode(inner, "item")
            );
            let _ = writeln!(
                out,
                "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {t} {{\n        let list = try FrusPluginValues.list(value, at)\n        var out: {t} = []\n        for (i, item) in list.enumerated() {{\n            out.append(try {})\n        }}\n        return out\n    }}\n",
                decode(inner, "item", "\"\\(at)[\\(i)]\"")
            );
        }
        Shape::Map(inner) => {
            let _ = writeln!(
                out,
                "    static func frusEncode{m}(_ value: {t}) -> Any {{\n        value.mapValues {{ item -> Any in {} }}\n    }}\n",
                encode(inner, "item")
            );
            let _ = writeln!(
                out,
                "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {t} {{\n        let map = try FrusPluginValues.map(value, at)\n        var out: {t} = [:]\n        for (key, item) in map {{\n            out[key] = try {}\n        }}\n        return out\n    }}\n",
                decode(inner, "item", "\"\\(at).\\(key)\"")
            );
        }
        Shape::Named(name) => match model.type_def(name) {
            Some(TypeDef::Struct(s)) => {
                let entries: Vec<String> = s
                    .fields
                    .iter()
                    .map(|f| {
                        format!(
                            "            {}: {},",
                            quoted(&f.wire),
                            encode(&f.shape, &format!("value.{}", ident(&f.ident)))
                        )
                    })
                    .collect();
                let body = if entries.is_empty() {
                    "        let map: [String: Any] = [:]\n        return map".to_string()
                } else {
                    format!(
                        "        let map: [String: Any] = [\n{}\n        ]\n        return map",
                        entries.join("\n")
                    )
                };
                let _ = writeln!(
                    out,
                    "    static func frusEncode{m}(_ value: {name}) -> Any {{\n{body}\n    }}\n"
                );
                let fields: Vec<String> = s
                    .fields
                    .iter()
                    .map(|f| {
                        let read = decode(
                            &f.shape,
                            &format!("map[{}]", quoted(&f.wire)),
                            &format!("at + {}", quoted(&format!(".{}", f.wire))),
                        );
                        let value = match absent(model, &f.shape) {
                            Some(default) if f.may_be_absent => {
                                format!("map[{}] == nil ? {default} : {read}", quoted(&f.wire))
                            }
                            _ => read,
                        };
                        format!("            {}: {value}", ident(&f.ident).trim_matches('`'))
                    })
                    .collect();
                let _ = writeln!(
                    out,
                    "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {name} {{\n        let map = try FrusPluginValues.map(value, at)\n{}        return try {name}({}{}{})\n    }}\n",
                    if fields.is_empty() { "        _ = map\n" } else { "" },
                    if fields.is_empty() { "" } else { "\n" },
                    fields.join(",\n"),
                    if fields.is_empty() { "" } else { "\n        " },
                );
            }
            Some(TypeDef::Enum(_)) => {
                let _ = writeln!(
                    out,
                    "    static func frusEncode{m}(_ value: {name}) -> Any {{\n        value.rawValue\n    }}\n"
                );
                let _ = writeln!(
                    out,
                    "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {name} {{\n        let wire = try FrusPluginValues.string(value, at)\n        guard let each = {name}(rawValue: wire) else {{\n            throw FrusPluginMismatch(description: \"\\(at): no {name} \\\"\\(wire)\\\"\")\n        }}\n        return each\n    }}\n"
                );
            }
            None => {}
        },
        _ => {}
    }
}
