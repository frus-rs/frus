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
            // Milestone 881: a case per variant, its values associated (labelled for a
            // struct variant's fields).
            TypeDef::Enum(e) if !e.is_plain() => {
                use super::types::VariantData;
                docs(&mut out, &e.docs, "    ");
                let recursive = e.variants.iter().any(|v| v.data != VariantData::Unit);
                let _ = writeln!(
                    out,
                    "    {}enum {} {{",
                    if recursive { "indirect " } else { "" },
                    e.name
                );
                for v in &e.variants {
                    docs(&mut out, &v.docs, "        ");
                    let values = match &v.data {
                        VariantData::Unit => String::new(),
                        VariantData::Newtype(shape) => format!("({})", ty(shape, "")),
                        VariantData::Tuple(shapes) => format!(
                            "({})",
                            shapes
                                .iter()
                                .map(|s| ty(s, ""))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        VariantData::Struct(fields) if fields.is_empty() => String::new(),
                        VariantData::Struct(fields) => format!(
                            "({})",
                            fields
                                .iter()
                                .map(|f| format!("{}: {}", ident(&f.ident), ty(&f.shape, "")))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    };
                    let _ = writeln!(
                        out,
                        "        case {}{values}",
                        ident(&lower_camel_variant(&v.ident))
                    );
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
                let values: Vec<String> = s
                    .fields
                    .iter()
                    .map(|f| format!("value.{}", ident(&f.ident)))
                    .collect();
                let body = build_dict(model, &s.fields, &values, "map", &[], "        ");
                let _ = writeln!(
                    out,
                    "    static func frusEncode{m}(_ value: {name}) -> Any {{\n{body}        return map\n    }}\n"
                );
                let mut prelude = String::new();
                let fields: Vec<String> =
                    decode_args(model, &s.fields, "map", "at", &[], "        ", &mut prelude)
                        .into_iter()
                        .map(|arg| format!("            {arg}"))
                        .collect();
                let _ = writeln!(
                    out,
                    "    static func frusDecode{m}(_ value: Any?, _ at: String) throws -> {name} {{\n        let map = try FrusPluginValues.map(value, at)\n{}{prelude}        return try {name}({}{}{})\n    }}\n",
                    if fields.is_empty() { "        _ = map\n" } else { "" },
                    if fields.is_empty() { "" } else { "\n" },
                    fields.join(",\n"),
                    if fields.is_empty() { "" } else { "\n        " },
                );
            }
            Some(TypeDef::Enum(e)) if !e.is_plain() => data_converters(out, model, e),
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

/// The lines declaring the dictionary `dict` that `fields` are written into, `values` being the
/// Swift expression of each field: a literal (`extra` entries first, a tag), then the entries of
/// the flattened fields merged in, which make it a `var`.
fn build_dict(
    model: &Model,
    fields: &[super::types::Field],
    values: &[String],
    dict: &str,
    extra: &[(String, String)],
    indent: &str,
) -> String {
    let mut out = String::new();
    let mut entries: Vec<String> = extra
        .iter()
        .map(|(key, value)| format!("{indent}    {}: {value},", quoted(key)))
        .collect();
    let mut merged = Vec::new();
    for (f, value) in fields.iter().zip(values) {
        if f.flatten {
            merged.push((f, value));
        } else {
            entries.push(format!(
                "{indent}    {}: {},",
                quoted(&f.wire),
                encode(&f.shape, value)
            ));
        }
    }
    let binding = if merged.is_empty() { "let" } else { "var" };
    if entries.is_empty() {
        let _ = writeln!(out, "{indent}{binding} {dict}: [String: Any] = [:]");
    } else {
        let _ = writeln!(
            out,
            "{indent}{binding} {dict}: [String: Any] = [\n{}\n{indent}]",
            entries.join("\n")
        );
    }
    for (f, value) in merged {
        match &f.shape {
            Shape::Map(inner) => {
                let _ = writeln!(
                    out,
                    "{indent}for (key, item) in {value} {{\n{indent}    {dict}[key] = {}\n{indent}}}",
                    encode(inner, "item")
                );
            }
            // A flattened enum of the default tagging (milestone 885): a unit variant is its
            // name, which becomes a key holding null, as `serde` writes it.
            shape @ Shape::Named(name) if is_external_enum(model, name) => {
                let _ = writeln!(
                    out,
                    "{indent}let frusFlat{camel} = {}\n{indent}if let name = frusFlat{camel} as? String {{\n{indent}    {dict}[name] = NSNull()\n{indent}}} else {{\n{indent}    for (key, item) in (frusFlat{camel} as? [String: Any]) ?? [:] {{\n{indent}        {dict}[key] = item\n{indent}    }}\n{indent}}}",
                    encode(shape, value),
                    camel = upper_camel(&f.ident)
                );
            }
            shape => {
                let _ = writeln!(
                    out,
                    "{indent}for (key, item) in ({} as? [String: Any]) ?? [:] {{\n{indent}    {dict}[key] = item\n{indent}}}",
                    encode(shape, value)
                );
            }
        }
    }
    out
}

/// The arguments (`label: value`) that build `fields` from the dictionary `map`, `at` a Swift
/// expression naming where, `taken` the other keys (a tag) a flattened map leaves. A flattened
/// map is gathered first, into `prelude`.
fn decode_args(
    model: &Model,
    fields: &[super::types::Field],
    map: &str,
    at: &str,
    taken: &[String],
    indent: &str,
    prelude: &mut String,
) -> Vec<String> {
    let mut args = Vec::new();
    for f in fields {
        let label = ident(&f.ident).trim_matches('`').to_string();
        let value = match (&f.shape, f.flatten) {
            (Shape::Map(inner), true) => {
                let mut known: Vec<String> = taken.to_vec();
                known.extend(super::java::wires(model, fields));
                let known: Vec<String> = known.iter().map(|w| quoted(w)).collect();
                let rest = format!("frusRest{}", upper_camel(&f.ident));
                let _ = writeln!(
                    prelude,
                    "{indent}let {rest}Known: [String] = [{}]\n{indent}var {rest}: {} = [:]\n{indent}for (key, item) in {map} where !{rest}Known.contains(key) {{\n{indent}    {rest}[key] = try {}\n{indent}}}",
                    known.join(", "),
                    ty(&f.shape, ""),
                    decode(inner, "item", &format!("\"\\({at}).\\(key)\""))
                );
                rest
            }
            // A flattened enum of the default tagging (milestone 885): the entry whose key is
            // one of its variants, handed to its decoder as the enum alone is written.
            (shape @ Shape::Named(name), true) if is_external_enum(model, name) => {
                let Some(TypeDef::Enum(e)) = model.type_def(name) else {
                    unreachable!()
                };
                let names: Vec<String> = e.variants.iter().map(|v| quoted(&v.wire)).collect();
                let one = format!("frusOne{}", upper_camel(&f.ident));
                let _ = writeln!(
                    prelude,
                    "{indent}var {one}Found: Any? = nil\n{indent}for name in [{}] where {map}[name] != nil {{\n{indent}    let held = {map}[name]\n{indent}    {one}Found = FrusPluginValues.isNull(held) ? name : [name: held as Any] as [String: Any]\n{indent}    break\n{indent}}}\n{indent}guard let {one} = {one}Found else {{\n{indent}    throw FrusPluginMismatch(description: \"\\({at}): no key names a {name}\")\n{indent}}}",
                    names.join(", ")
                );
                decode(shape, &one, at)
            }
            // A struct's decoder ignores the entries that are not its own; so does an enum's
            // tagged with `tag`, which reads its tag (and content) from the map.
            (shape, true) => decode(shape, map, at),
            (shape, false) => {
                let read = decode(
                    shape,
                    &format!("{map}[{}]", quoted(&f.wire)),
                    &format!("{at} + {}", quoted(&format!(".{}", f.wire))),
                );
                match absent(model, shape) {
                    Some(default) if f.may_be_absent => {
                        format!("{map}[{}] == nil ? {default} : {read}", quoted(&f.wire))
                    }
                    _ => read,
                }
            }
        };
        args.push(format!("{label}: {value}"));
    }
    args
}

/// `frusEncodeX` and `frusDecodeX` of an enum whose variants carry data (milestone 881), on
/// the wire as `serde` tags it (see `types::Tagging`).
fn data_converters(out: &mut String, model: &Model, e: &super::types::EnumDef) {
    use super::types::{Tagging, VariantData};
    let name = &e.name;
    let case = |v: &super::types::Variant| ident(&lower_camel_variant(&v.ident));
    let count = |v: &super::types::Variant| match &v.data {
        VariantData::Unit => 0,
        VariantData::Newtype(_) => 1,
        VariantData::Tuple(shapes) => shapes.len(),
        VariantData::Struct(fields) => fields.len(),
    };

    // Encoding: a case per variant.
    let _ = writeln!(
        out,
        "    static func frusEncode{name}(_ value: {name}) -> Any {{\n        switch value {{"
    );
    for v in &e.variants {
        let n = count(v);
        let bound: Vec<String> = (0..n).map(|i| format!("v{i}")).collect();
        let pattern = if n == 0 {
            format!(".{}", case(v))
        } else {
            format!(
                ".{}({})",
                case(v),
                bound
                    .iter()
                    .map(|b| format!("let {b}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let _ = writeln!(out, "        case {pattern}:");
        let wire = quoted(&v.wire);
        // The variant's data as one value, for the forms that hold it under a key.
        let data = |out: &mut String| -> String {
            match &v.data {
                VariantData::Unit => "NSNull()".to_string(),
                VariantData::Newtype(shape) => encode(shape, "v0"),
                VariantData::Tuple(shapes) => {
                    let items: Vec<String> = shapes
                        .iter()
                        .enumerate()
                        .map(|(i, s)| encode(s, &format!("v{i}")))
                        .collect();
                    format!("[{}] as [Any]", items.join(", "))
                }
                VariantData::Struct(fields) => {
                    out.push_str(&build_dict(
                        model,
                        fields,
                        &bound,
                        "data",
                        &[],
                        "            ",
                    ));
                    "data".to_string()
                }
            }
        };
        match &e.tagging {
            Tagging::Untagged => {
                let held = data(out);
                let _ = writeln!(out, "            return {held}");
            }
            Tagging::External if v.data == VariantData::Unit => {
                let _ = writeln!(out, "            return {wire}");
            }
            Tagging::External => {
                let held = data(out);
                let _ = writeln!(out, "            return [{wire}: {held}] as [String: Any]");
            }
            Tagging::Adjacent { tag, content } => {
                if v.data == VariantData::Unit {
                    let _ = writeln!(
                        out,
                        "            return [{}: {wire}] as [String: Any]",
                        quoted(tag)
                    );
                } else {
                    let held = data(out);
                    let _ = writeln!(
                        out,
                        "            return [{}: {wire}, {}: {held}] as [String: Any]",
                        quoted(tag),
                        quoted(content)
                    );
                }
            }
            Tagging::Internal { tag } => match &v.data {
                VariantData::Struct(fields) => {
                    out.push_str(&build_dict(
                        model,
                        fields,
                        &bound,
                        "data",
                        &[(tag.clone(), wire.clone())],
                        "            ",
                    ));
                    let _ = writeln!(out, "            return data");
                }
                VariantData::Newtype(shape) => {
                    let _ = writeln!(
                        out,
                        "            var data = ({} as? [String: Any]) ?? [:]\n            data[{}] = {wire}\n            return data",
                        encode(shape, "v0"),
                        quoted(tag)
                    );
                }
                _ => {
                    let _ = writeln!(
                        out,
                        "            return [{}: {wire}] as [String: Any]",
                        quoted(tag)
                    );
                }
            },
        }
    }
    let _ = writeln!(out, "        }}\n    }}\n");

    // Decoding an untagged enum: each variant in turn, the first that reads the value.
    if e.tagging == Tagging::Untagged {
        untagged_decoder(out, model, e);
        return;
    }
    // Decoding: which variant, then its data.
    let _ = writeln!(
        out,
        "    static func frusDecode{name}(_ value: Any?, _ at: String) throws -> {name} {{\n        let wire: String\n        let data: Any?"
    );
    let mut taken: Vec<String> = Vec::new();
    match &e.tagging {
        // Read above, variant by variant.
        Tagging::Untagged => unreachable!("an untagged enum has its own decoder"),
        Tagging::External => {
            let _ = writeln!(
                out,
                "        if let text = value as? String {{\n            wire = text\n            data = nil\n        }} else {{\n            let map = try FrusPluginValues.map(value, at)\n            guard map.count == 1, let entry = map.first else {{\n                throw FrusPluginMismatch(description: \"\\(at): a {name} is a variant's name, or a map of one entry\")\n            }}\n            wire = entry.key\n            data = entry.value\n        }}"
            );
        }
        Tagging::Internal { tag } => {
            taken.push(tag.clone());
            let _ = writeln!(
                out,
                "        let map = try FrusPluginValues.map(value, at)\n        wire = try FrusPluginValues.string(map[{}], at + {})\n        data = map",
                quoted(tag),
                quoted(&format!(".{tag}"))
            );
        }
        Tagging::Adjacent { tag, content } => {
            let _ = writeln!(
                out,
                "        let map = try FrusPluginValues.map(value, at)\n        wire = try FrusPluginValues.string(map[{}], at + {})\n        data = map[{}]",
                quoted(tag),
                quoted(&format!(".{tag}")),
                quoted(content)
            );
        }
    }
    let _ = writeln!(out, "        switch wire {{");
    for v in &e.variants {
        let here = format!("at + {}", quoted(&format!(".{}", v.wire)));
        let built = format!("{name}.{}", case(v));
        let _ = writeln!(out, "        case {}:", quoted(&v.wire));
        match &v.data {
            VariantData::Unit => {
                let _ = writeln!(out, "            return {built}");
            }
            VariantData::Newtype(shape) => {
                let at = match &e.tagging {
                    Tagging::Internal { .. } => "at".to_string(),
                    _ => here.clone(),
                };
                let _ = writeln!(
                    out,
                    "            return try {built}({})",
                    decode(shape, "data", &at)
                );
            }
            VariantData::Tuple(shapes) => {
                let _ = writeln!(
                    out,
                    "            let list = try FrusPluginValues.list(data, {here})\n            guard list.count == {n} else {{\n                throw FrusPluginMismatch(description: \"\\({here}): {n} values, not \\(list.count)\")\n            }}",
                    n = shapes.len()
                );
                let values: Vec<String> = shapes
                    .iter()
                    .enumerate()
                    .map(|(i, s)| decode(s, &format!("list[{i}]"), &format!("{here} + \"[{i}]\"")))
                    .collect();
                let _ = writeln!(out, "            return try {built}({})", values.join(", "));
            }
            VariantData::Struct(fields) => {
                let _ = writeln!(
                    out,
                    "            let fields = try FrusPluginValues.map(data, {here})"
                );
                let mut prelude = String::new();
                let args = decode_args(
                    model,
                    fields,
                    "fields",
                    &format!("({here})"),
                    &taken,
                    "            ",
                    &mut prelude,
                );
                out.push_str(&prelude);
                if args.is_empty() {
                    let _ = writeln!(out, "            _ = fields\n            return {built}");
                } else {
                    let _ = writeln!(
                        out,
                        "            return try {built}(\n{}\n            )",
                        args.iter()
                            .map(|a| format!("                {a}"))
                            .collect::<Vec<_>>()
                            .join(",\n")
                    );
                }
            }
        }
    }
    let _ = writeln!(
        out,
        "        default:\n            _ = data\n            throw FrusPluginMismatch(description: \"\\(at): no {name} \\\"\\(wire)\\\"\")\n        }}\n    }}\n"
    );
}

/// Whether `name` is an enum of the plugin's tagged the default way (its flattened form needs
/// its own merge and lookup, milestone 885).
fn is_external_enum(model: &Model, name: &str) -> bool {
    matches!(model.type_def(name), Some(TypeDef::Enum(e)) if e.tagging == super::types::Tagging::External)
}

/// `frusDecodeX` of an untagged enum (milestone 885): the variants tried in the order declared,
/// as `serde` tries them, the first that reads the value winning.
fn untagged_decoder(out: &mut String, model: &Model, e: &super::types::EnumDef) {
    use super::types::VariantData;
    let name = &e.name;
    let case = |v: &super::types::Variant| ident(&lower_camel_variant(&v.ident));
    let _ = writeln!(
        out,
        "    static func frusDecode{name}(_ value: Any?, _ at: String) throws -> {name} {{"
    );
    for v in &e.variants {
        let built = format!("{name}.{}", case(v));
        match &v.data {
            VariantData::Unit => {
                let _ = writeln!(
                    out,
                    "        if FrusPluginValues.isNull(value) {{\n            return {built}\n        }}"
                );
            }
            VariantData::Newtype(shape) => {
                let _ = writeln!(
                    out,
                    "        if let read = try? {built}({}) {{\n            return read\n        }}",
                    decode(shape, "value", "at")
                );
            }
            VariantData::Tuple(shapes) => {
                let values: Vec<String> = shapes
                    .iter()
                    .enumerate()
                    .map(|(i, s)| decode(s, &format!("list[{i}]"), &format!("at + \"[{i}]\"")))
                    .collect();
                let _ = writeln!(
                    out,
                    "        if let list = value as? [Any], list.count == {}, let read = try? {built}({}) {{\n            return read\n        }}",
                    shapes.len(),
                    values.join(", ")
                );
            }
            VariantData::Struct(fields) => {
                let mut prelude = String::new();
                let args = decode_args(
                    model,
                    fields,
                    "fields",
                    "at",
                    &[],
                    "                ",
                    &mut prelude,
                );
                let body = if args.is_empty() {
                    format!("_ = fields\n                return {built}")
                } else {
                    format!(
                        "return try {built}(\n{}\n                )",
                        args.iter()
                            .map(|a| format!("                    {a}"))
                            .collect::<Vec<_>>()
                            .join(",\n")
                    )
                };
                let _ = writeln!(
                    out,
                    "        if let read = try? ({{ () throws -> {name} in\n                let fields = try FrusPluginValues.map(value, at)\n{prelude}                {body}\n            }})() {{\n            return read\n        }}"
                );
            }
        }
    }
    let _ = writeln!(
        out,
        "        throw FrusPluginMismatch(description: \"\\(at): no variant of {name} reads it\")\n    }}\n"
    );
}
