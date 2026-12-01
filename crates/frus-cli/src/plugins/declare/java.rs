// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The Android side's typed base, in Java (Kotlin extends it too): an abstract class named
//! after the declaration, extending `dev.frus.plugin.FrusPlugin`. It decodes each call's
//! arguments and dispatches by name; its abstract methods are what the handler must write.

use std::fmt::Write;

use super::model::{lower_camel, Shape};
use super::types::TypeDef;
use super::Model;

const KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
    "var",
    "record",
    "yield",
];

/// A Rust name as a Java identifier: `set_level` → `setLevel`, a keyword gets a `_`.
pub(crate) fn ident(name: &str) -> String {
    let camel = lower_camel(name);
    if KEYWORDS.contains(&camel.as_str()) {
        camel + "_"
    } else {
        camel
    }
}

/// A Rust name as a Java constant: `NotCharging` → `NOT_CHARGING`.
pub(crate) fn constant(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.char_indices() {
        if i > 0 && ch.is_uppercase() {
            out.push('_');
        }
        out.push(ch.to_ascii_uppercase());
    }
    out
}

/// A Java string literal.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The Java type of `shape`: primitive where it can be, boxed inside generics and optionals.
fn ty(shape: &Shape, boxed: bool) -> String {
    match shape {
        Shape::Unit => "Void".into(),
        Shape::Bool if boxed => "Boolean".into(),
        Shape::Bool => "boolean".into(),
        Shape::Int | Shape::Long if boxed => "Long".into(),
        Shape::Int | Shape::Long => "long".into(),
        Shape::Float if boxed => "Double".into(),
        Shape::Float => "double".into(),
        Shape::Text => "String".into(),
        Shape::Bytes => "byte[]".into(),
        Shape::Optional(inner) => ty(inner, true),
        Shape::List(inner) => format!("java.util.List<{}>", ty(inner, true)),
        Shape::Map(inner) => format!("java.util.Map<String, {}>", ty(inner, true)),
        Shape::Named(name) => name.clone(),
    }
}

/// A name for `shape` in its converters' names: `ListOptBattery`.
fn mangle(shape: &Shape) -> String {
    match shape {
        Shape::Unit => "Unit".into(),
        Shape::Bool => "Bool".into(),
        Shape::Int => "Int".into(),
        Shape::Long => "Long".into(),
        Shape::Float => "Double".into(),
        Shape::Text => "String".into(),
        Shape::Bytes => "Bytes".into(),
        Shape::Optional(inner) => format!("Opt{}", mangle(inner)),
        Shape::List(inner) => format!("List{}", mangle(inner)),
        Shape::Map(inner) => format!("Map{}", mangle(inner)),
        Shape::Named(name) => name.clone(),
    }
}

/// `expr` (of `shape`'s Java type) as what the codec takes.
fn encode(shape: &Shape, expr: &str) -> String {
    match shape {
        Shape::Unit => "null".into(),
        Shape::Bool | Shape::Int | Shape::Long | Shape::Float | Shape::Text | Shape::Bytes => {
            expr.into()
        }
        _ => format!("encode{}({expr})", mangle(shape)),
    }
}

/// A decoded `expr` read as `shape`'s Java type; `at` is a Java expression naming where.
fn decode(shape: &Shape, expr: &str, at: &str) -> String {
    const V: &str = "dev.frus.plugin.PluginValues";
    match shape {
        Shape::Unit => "null".into(),
        Shape::Bool => format!("{V}.bool({expr}, {at})"),
        Shape::Int | Shape::Long => format!("{V}.integer({expr}, {at})"),
        Shape::Float => format!("{V}.real({expr}, {at})"),
        Shape::Text => format!("{V}.text({expr}, {at})"),
        Shape::Bytes => format!("{V}.bytes({expr}, {at})"),
        _ => format!("decode{}({expr}, {at})", mangle(shape)),
    }
}

/// `/** ... */` from doc lines, indented.
fn javadoc(out: &mut String, lines: &[String], indent: &str) {
    if lines.is_empty() {
        return;
    }
    let lines = &super::wrapped(lines, 93 - indent.len());
    let escape = |line: &str| line.replace('\\', "&#92;").replace("*/", "*&#47;");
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

/// The Java file of `model`, in `package`.
pub(crate) fn generate(model: &Model, package: &str) -> String {
    let name = model.name();
    let d = &model.declaration;
    let mut out = String::new();
    for line in super::header(model) {
        let _ = writeln!(out, "// {line}");
    }
    if !package.is_empty() {
        let _ = writeln!(out, "package {package};");
    }
    out.push('\n');
    let mut docs = d.docs.clone();
    if !docs.is_empty() {
        docs.push(String::new());
    }
    docs.push(
        "The typed base of this plugin's Android side: the handler extends it and writes each \
         method. Every method runs on Android's main thread; an answer is given once, from any \
         thread."
            .into(),
    );
    javadoc(&mut out, &docs, "");
    let _ = writeln!(
        out,
        "public abstract class {name} extends dev.frus.plugin.FrusPlugin {{"
    );

    // The calls and events the handler writes.
    for method in &d.methods {
        javadoc(&mut out, &method.docs, "    ");
        let mut params: Vec<String> = method
            .params
            .iter()
            .map(|p| format!("{} {}", ty(&p.shape, false), ident(&p.name.clone())))
            .collect();
        params.push(format!(
            "dev.frus.plugin.Answer<{}> {}",
            ty(&method.answer, true),
            super::model::answer_param(&method.params, ident)
        ));
        let _ = writeln!(
            out,
            "    public abstract void {}({});\n",
            ident(&method.name.clone()),
            params.join(", ")
        );
    }
    for event in &d.events {
        let wire = event.name.clone();
        let camel = super::model::upper_camel(&wire);
        let mut docs = event.docs.clone();
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push(format!(
            "The first subscriber to `{wire}` arrived: send its values to {{@code events}} until \
             {{@link #cancel{camel}}}."
        ));
        javadoc(&mut out, &docs, "    ");
        let _ = writeln!(
            out,
            "    public abstract void listen{camel}(dev.frus.plugin.Emitter<{}> events);\n",
            ty(&event.shape, true)
        );
        let _ = writeln!(
            out,
            "    /** The last subscriber to `{wire}` left: stop sending. */\n    public void \
             cancel{camel}() {{}}\n"
        );
    }

    // The dispatch.
    let _ = writeln!(out, "    @Override");
    let _ = writeln!(
        out,
        "    public final void onCall(dev.frus.plugin.PluginCall frus$call, dev.frus.plugin.PluginResult frus$result) {{"
    );
    let _ = writeln!(out, "        switch (frus$call.method) {{");
    for method in &d.methods {
        let wire = method.name.clone();
        let _ = writeln!(out, "            case {}: {{", quoted(&wire));
        let mut names = Vec::new();
        if !method.params.is_empty() {
            for p in &method.params {
                let _ = writeln!(
                    out,
                    "                final {} {};",
                    ty(&p.shape, false),
                    ident(&p.name.clone())
                );
            }
            let _ = writeln!(out, "                try {{");
            for p in &method.params {
                let arg = p.name.clone();
                let local = ident(&arg);
                let _ = writeln!(
                    out,
                    "                    {local} = {};",
                    decode(
                        &p.shape,
                        &format!(
                            "dev.frus.plugin.PluginValues.arg(frus$call.arguments, {})",
                            quoted(&arg)
                        ),
                        &quoted(&format!("the argument `{arg}` of `{wire}`")),
                    )
                );
                names.push(local);
            }
            let _ = writeln!(
                out,
                "                }} catch (IllegalArgumentException frus$error) {{"
            );
            let _ = writeln!(
                out,
                "                    frus$result.error(\"codec\", frus$error.getMessage(), null);"
            );
            let _ = writeln!(out, "                    return;");
            let _ = writeln!(out, "                }}");
        }
        names.push(format!(
            "new dev.frus.plugin.Answer<{}>(frus$result, ENCODE_{})",
            ty(&method.answer, true),
            mangle(&method.answer).to_ascii_uppercase()
        ));
        let _ = writeln!(
            out,
            "                {}({});",
            ident(&wire),
            names.join(", ")
        );
        let _ = writeln!(out, "                return;");
        let _ = writeln!(out, "            }}");
    }
    let _ = writeln!(out, "            default:");
    let _ = writeln!(out, "                frus$result.notImplemented();");
    let _ = writeln!(out, "        }}");
    let _ = writeln!(out, "    }}\n");

    if !d.events.is_empty() {
        let _ = writeln!(out, "    @Override");
        let _ = writeln!(
            out,
            "    public final void onListen(String frus$event, dev.frus.plugin.PluginEventSink frus$sink) {{"
        );
        let _ = writeln!(out, "        switch (frus$event) {{");
        for event in &d.events {
            let wire = event.name.clone();
            let _ = writeln!(out, "            case {}:", quoted(&wire));
            let _ = writeln!(
                out,
                "                listen{}(new dev.frus.plugin.Emitter<{}>(frus$sink, ENCODE_{}));",
                super::model::upper_camel(&wire),
                ty(&event.shape, true),
                mangle(&event.shape).to_ascii_uppercase()
            );
            let _ = writeln!(out, "                return;");
        }
        let _ = writeln!(out, "            default:");
        let _ = writeln!(
            out,
            "                super.onListen(frus$event, frus$sink);"
        );
        let _ = writeln!(out, "        }}");
        let _ = writeln!(out, "    }}\n");
        let _ = writeln!(out, "    @Override");
        let _ = writeln!(out, "    public final void onCancel(String frus$event) {{");
        let _ = writeln!(out, "        switch (frus$event) {{");
        for event in &d.events {
            let wire = event.name.clone();
            let _ = writeln!(out, "            case {}:", quoted(&wire));
            let _ = writeln!(
                out,
                "                cancel{}();",
                super::model::upper_camel(&wire)
            );
            let _ = writeln!(out, "                return;");
        }
        let _ = writeln!(out, "            default:");
        let _ = writeln!(out, "        }}");
        let _ = writeln!(out, "    }}\n");
    }

    // The plugin's types.
    for def in &model.types {
        match def {
            TypeDef::Struct(s) => {
                javadoc(&mut out, &s.docs, "    ");
                let _ = writeln!(out, "    public static final class {} {{", s.name);
                for field in &s.fields {
                    javadoc(&mut out, &field.docs, "        ");
                    let _ = writeln!(
                        out,
                        "        public {} {};",
                        ty(&field.shape, false),
                        ident(&field.ident)
                    );
                }
                let _ = writeln!(out, "\n        public {}() {{}}", s.name);
                if !s.fields.is_empty() {
                    let params: Vec<String> = s
                        .fields
                        .iter()
                        .map(|f| format!("{} {}", ty(&f.shape, false), ident(&f.ident)))
                        .collect();
                    let _ = writeln!(out, "\n        public {}({}) {{", s.name, params.join(", "));
                    for f in &s.fields {
                        let _ = writeln!(out, "            this.{0} = {0};", ident(&f.ident));
                    }
                    let _ = writeln!(out, "        }}");
                }
                let parts: Vec<String> = s
                    .fields
                    .iter()
                    .map(|f| {
                        let value = match f.shape {
                            Shape::Bytes => format!(
                                "({0} == null ? \"null\" : {0}.length + \" bytes\")",
                                ident(&f.ident)
                            ),
                            _ => ident(&f.ident),
                        };
                        format!("{} + {value}", quoted(&format!("{}=", f.ident)))
                    })
                    .collect();
                let body = if parts.is_empty() {
                    quoted(&format!("{} {{}}", s.name))
                } else {
                    format!(
                        "{} + {} + \"}}\"",
                        quoted(&format!("{} {{", s.name)),
                        parts.join(" + \", \" + ")
                    )
                };
                let _ = writeln!(
                    out,
                    "\n        @Override\n        public String toString() {{\n            return {body};\n        }}"
                );
                let _ = writeln!(out, "    }}\n");
            }
            TypeDef::Enum(e) => {
                javadoc(&mut out, &e.docs, "    ");
                let _ = writeln!(out, "    public enum {} {{", e.name);
                for (i, v) in e.variants.iter().enumerate() {
                    javadoc(&mut out, &v.docs, "        ");
                    let end = if i + 1 == e.variants.len() { ";" } else { "," };
                    let _ = writeln!(
                        out,
                        "        {}({}){end}",
                        constant(&v.ident),
                        quoted(&v.wire)
                    );
                }
                if e.variants.is_empty() {
                    let _ = writeln!(out, "        ;");
                }
                let _ = writeln!(out, "\n        /** The name on the wire. */");
                let _ = writeln!(out, "        public final String wire;\n");
                let _ = writeln!(out, "        {}(String wire) {{", e.name);
                let _ = writeln!(out, "            this.wire = wire;");
                let _ = writeln!(out, "        }}");
                let _ = writeln!(out, "    }}\n");
            }
        }
    }

    // The converters, and an encoder per answer and event type.
    let shapes = model.shapes();
    let mut encoders: Vec<&Shape> = d.methods.iter().map(|m| &m.answer).collect();
    encoders.extend(d.events.iter().map(|e| &e.shape));
    encoders.sort();
    encoders.dedup();
    for shape in encoders {
        let boxed = ty(shape, true);
        let _ = writeln!(
            out,
            "    private static final dev.frus.plugin.Encoder<{boxed}> ENCODE_{} =\n            new dev.frus.plugin.Encoder<{boxed}>() {{\n                @Override\n                public Object encode({boxed} value) {{\n                    return {};\n                }}\n            }};\n",
            mangle(shape).to_ascii_uppercase(),
            encode(shape, "value")
        );
    }
    for shape in &shapes {
        converters(&mut out, model, shape);
    }
    // Trailing blank line before the brace is not wanted.
    while out.ends_with("\n\n") {
        out.pop();
    }
    out.push_str("}\n");
    out
}

/// What a field of `shape` the Rust side left out reads as (`#[serde(default)]`,
/// `skip_serializing_if`): the type's default; `None` for an enum, which has none.
fn absent(model: &Model, shape: &Shape) -> Option<String> {
    Some(match shape {
        Shape::Unit | Shape::Optional(_) => "null".into(),
        Shape::Bool => "false".into(),
        Shape::Int | Shape::Long => "0L".into(),
        Shape::Float => "0.0".into(),
        Shape::Text => "\"\"".into(),
        Shape::Bytes => "new byte[0]".into(),
        Shape::List(inner) => format!("new java.util.ArrayList<{}>()", ty(inner, true)),
        Shape::Map(inner) => format!("new java.util.LinkedHashMap<String, {}>()", ty(inner, true)),
        Shape::Named(name) => match model.type_def(name)? {
            TypeDef::Struct(_) => format!(
                "decode{}(new java.util.LinkedHashMap<String, Object>(), at)",
                mangle(shape)
            ),
            TypeDef::Enum(_) => return None,
        },
    })
}

/// `encodeX` and `decodeX` for one shape that needs them.
fn converters(out: &mut String, model: &Model, shape: &Shape) {
    let m = mangle(shape);
    let t = ty(shape, true);
    match shape {
        Shape::Optional(inner) => {
            let _ = writeln!(
                out,
                "    static Object encode{m}({t} value) {{\n        return value == null ? null : {};\n    }}\n",
                encode(inner, "value")
            );
            let _ = writeln!(
                out,
                "    static {t} decode{m}(Object value, String at) {{\n        return value == null ? null : {};\n    }}\n",
                decode(inner, "value", "at")
            );
        }
        Shape::List(inner) => {
            let it = ty(inner, true);
            let _ = writeln!(
                out,
                "    static Object encode{m}({t} value) {{\n        if (value == null) return null;\n        java.util.ArrayList<Object> out = new java.util.ArrayList<Object>(value.size());\n        for ({it} item : value) out.add({});\n        return out;\n    }}\n",
                encode(inner, "item")
            );
            let _ = writeln!(
                out,
                "    static {t} decode{m}(Object value, String at) {{\n        java.util.List<?> list = dev.frus.plugin.PluginValues.list(value, at);\n        java.util.ArrayList<{it}> out = new java.util.ArrayList<{it}>(list.size());\n        for (int i = 0; i < list.size(); i++) out.add({});\n        return out;\n    }}\n",
                decode(inner, "list.get(i)", "at + \"[\" + i + \"]\"")
            );
        }
        Shape::Map(inner) => {
            let it = ty(inner, true);
            let _ = writeln!(
                out,
                "    static Object encode{m}({t} value) {{\n        if (value == null) return null;\n        java.util.LinkedHashMap<String, Object> out = new java.util.LinkedHashMap<String, Object>();\n        for (java.util.Map.Entry<String, {it}> entry : value.entrySet()) {{\n            out.put(entry.getKey(), {});\n        }}\n        return out;\n    }}\n",
                encode(inner, "entry.getValue()")
            );
            let _ = writeln!(
                out,
                "    static {t} decode{m}(Object value, String at) {{\n        java.util.Map<?, ?> map = dev.frus.plugin.PluginValues.map(value, at);\n        java.util.LinkedHashMap<String, {it}> out = new java.util.LinkedHashMap<String, {it}>();\n        for (java.util.Map.Entry<?, ?> entry : map.entrySet()) {{\n            String key = dev.frus.plugin.PluginValues.text(entry.getKey(), at + \" (a key)\");\n            out.put(key, {});\n        }}\n        return out;\n    }}\n",
                decode(inner, "entry.getValue()", "at + \".\" + key")
            );
        }
        Shape::Named(name) => match model.type_def(name) {
            Some(TypeDef::Struct(s)) => {
                let _ = writeln!(
                    out,
                    "    static Object encode{m}({name} value) {{\n        if (value == null) return null;\n        java.util.LinkedHashMap<String, Object> out = new java.util.LinkedHashMap<String, Object>();"
                );
                for f in &s.fields {
                    let _ = writeln!(
                        out,
                        "        out.put({}, {});",
                        quoted(&f.wire),
                        encode(&f.shape, &format!("value.{}", ident(&f.ident)))
                    );
                }
                let _ = writeln!(out, "        return out;\n    }}\n");
                let _ = writeln!(
                    out,
                    "    static {name} decode{m}(Object value, String at) {{\n        java.util.Map<?, ?> map = dev.frus.plugin.PluginValues.map(value, at);\n        {name} out = new {name}();"
                );
                for f in &s.fields {
                    let read = decode(
                        &f.shape,
                        &format!("map.get({})", quoted(&f.wire)),
                        &format!("at + {}", quoted(&format!(".{}", f.wire))),
                    );
                    let value = match absent(model, &f.shape) {
                        Some(default) if f.may_be_absent => {
                            format!("map.containsKey({}) ? {read} : {default}", quoted(&f.wire))
                        }
                        _ => read,
                    };
                    let _ = writeln!(out, "        out.{} = {value};", ident(&f.ident));
                }
                let _ = writeln!(out, "        return out;\n    }}\n");
            }
            Some(TypeDef::Enum(_)) => {
                let _ = writeln!(
                    out,
                    "    static Object encode{m}({name} value) {{\n        return value == null ? null : value.wire;\n    }}\n"
                );
                let _ = writeln!(
                    out,
                    "    static {name} decode{m}(Object value, String at) {{\n        String wire = dev.frus.plugin.PluginValues.text(value, at);\n        for ({name} each : {name}.values()) {{\n            if (each.wire.equals(wire)) return each;\n        }}\n        throw new IllegalArgumentException(at + \": no {name} \\\"\" + wire + \"\\\"\");\n    }}\n"
                );
            }
            None => {}
        },
        _ => {}
    }
}
