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

/// The Java type of `shape` written inside the class of an enum whose variants carry data:
/// every name qualified, since a variant's class (`Event.String`, `Event.Battery`) would hide
/// `java.lang`'s or the plugin's own type of that name there.
fn ty_in(shape: &Shape, boxed: bool, owner: &str) -> String {
    match shape {
        Shape::Unit => "java.lang.Void".into(),
        Shape::Bool if boxed => "java.lang.Boolean".into(),
        Shape::Int | Shape::Long if boxed => "java.lang.Long".into(),
        Shape::Float if boxed => "java.lang.Double".into(),
        Shape::Text => "java.lang.String".into(),
        Shape::Optional(inner) => ty_in(inner, true, owner),
        Shape::List(inner) => format!("java.util.List<{}>", ty_in(inner, true, owner)),
        Shape::Map(inner) => format!(
            "java.util.Map<java.lang.String, {}>",
            ty_in(inner, true, owner)
        ),
        Shape::Named(name) => format!("{owner}.{name}"),
        other => ty(other, boxed),
    }
}

/// A field of a generated class: its Java type and name, its docs, and what its `toString`
/// calls it.
struct Member {
    ty: String,
    name: String,
    docs: Vec<String>,
    bytes: bool,
    label: String,
}

/// The fields, constructors and `toString` of a generated class named `class`, its `toString`
/// starting with `title`; `inner` is written between the constructors and `toString` (a
/// variant's `wire()`). `wrap` makes `toString` read `Title(a, b)` (a tuple) rather than
/// `Title {a=.., b=..}`.
fn members(
    out: &mut String,
    indent: &str,
    class: &str,
    title: &str,
    fields: &[Member],
    inner: &str,
    wrap: bool,
) {
    for field in fields {
        javadoc(out, &field.docs, indent);
        let _ = writeln!(out, "{indent}public {} {};", field.ty, field.name);
    }
    let _ = writeln!(out, "\n{indent}public {class}() {{}}");
    if !fields.is_empty() {
        let params: Vec<String> = fields
            .iter()
            .map(|f| format!("{} {}", f.ty, f.name))
            .collect();
        let _ = writeln!(out, "\n{indent}public {class}({}) {{", params.join(", "));
        for f in fields {
            let _ = writeln!(out, "{indent}    this.{0} = {0};", f.name);
        }
        let _ = writeln!(out, "{indent}}}");
    }
    out.push_str(inner);
    let parts: Vec<String> = fields
        .iter()
        .map(|f| {
            let value = if f.bytes {
                format!("({0} == null ? \"null\" : {0}.length + \" bytes\")", f.name)
            } else {
                f.name.clone()
            };
            if wrap {
                value
            } else {
                format!("{} + {value}", quoted(&format!("{}=", f.label)))
            }
        })
        .collect();
    let body = match (parts.is_empty(), wrap) {
        (true, true) => quoted(title),
        (true, false) => quoted(&format!("{title} {{}}")),
        (false, true) => format!(
            "{} + {} + \")\"",
            quoted(&format!("{title}(")),
            parts.join(" + \", \" + ")
        ),
        (false, false) => format!(
            "{} + {} + \"}}\"",
            quoted(&format!("{title} {{")),
            parts.join(" + \", \" + ")
        ),
    };
    // Inside an enum's class a variant may be named `String`: the type is spelt in full there.
    let string = if title.contains('.') {
        "java.lang.String"
    } else {
        "String"
    };
    let _ = writeln!(
        out,
        "\n{indent}@Override\n{indent}public {string} toString() {{\n{indent}    return {body};\n{indent}}}"
    );
}

/// The members of a struct's (or a struct variant's) fields; `owner` qualifies the types
/// inside an enum's class.
fn field_members(fields: &[super::types::Field], owner: Option<&str>) -> Vec<Member> {
    fields
        .iter()
        .map(|f| Member {
            ty: match owner {
                Some(owner) => ty_in(&f.shape, false, owner),
                None => ty(&f.shape, false),
            },
            name: ident(&f.ident),
            docs: f.docs.clone(),
            bytes: f.shape == Shape::Bytes,
            label: f.ident.clone(),
        })
        .collect()
}

/// The class of an enum whose variants carry data (milestone 881): an abstract class named
/// after it, with a final class nested in it per variant, holding the variant's values (`value`
/// for one, `value0`, `value1`... for several) or its fields.
fn data_enum(out: &mut String, owner: &str, e: &super::types::EnumDef) {
    use super::types::VariantData;
    javadoc(out, &e.docs, "    ");
    let _ = writeln!(out, "    public abstract static class {} {{", e.name);
    let _ = writeln!(out, "        private {}() {{}}\n", e.name);
    let _ = writeln!(out, "        /** The variant's name on the wire. */");
    let _ = writeln!(out, "        public abstract java.lang.String wire();\n");
    for v in &e.variants {
        let values: Vec<Member> = match &v.data {
            VariantData::Unit => Vec::new(),
            VariantData::Newtype(shape) => vec![Member {
                ty: ty_in(shape, false, owner),
                name: "value".into(),
                docs: Vec::new(),
                bytes: *shape == Shape::Bytes,
                label: "value".into(),
            }],
            VariantData::Tuple(shapes) => shapes
                .iter()
                .enumerate()
                .map(|(i, shape)| Member {
                    ty: ty_in(shape, false, owner),
                    name: format!("value{i}"),
                    docs: Vec::new(),
                    bytes: *shape == Shape::Bytes,
                    label: format!("value{i}"),
                })
                .collect(),
            VariantData::Struct(fields) => field_members(fields, Some(owner)),
        };
        javadoc(out, &v.docs, "        ");
        let _ = writeln!(
            out,
            "        public static final class {} extends {} {{",
            v.ident, e.name
        );
        let wire = format!(
            "\n            @Override\n            public java.lang.String wire() {{\n                return {};\n            }}\n",
            quoted(&v.wire)
        );
        let wrap = !matches!(v.data, VariantData::Struct(_));
        members(
            out,
            "            ",
            &v.ident,
            &format!("{}.{}", e.name, v.ident),
            &values,
            &wire,
            wrap,
        );
        let _ = writeln!(out, "        }}\n");
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    let _ = writeln!(out, "    }}\n");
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
                members(
                    &mut out,
                    "        ",
                    &s.name,
                    &s.name,
                    &field_members(&s.fields, None),
                    "",
                    false,
                );
                let _ = writeln!(out, "    }}\n");
            }
            TypeDef::Enum(e) if !e.is_plain() => data_enum(&mut out, &name, e),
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
                put_fields(out, model, &s.fields, "value", "out", "        ");
                let _ = writeln!(out, "        return out;\n    }}\n");
                let _ = writeln!(
                    out,
                    "    static {name} decode{m}(Object value, String at) {{\n        java.util.Map<?, ?> map = dev.frus.plugin.PluginValues.map(value, at);\n        {name} out = new {name}();"
                );
                take_fields(out, model, &s.fields, "map", "out", "at", &[], "        ");
                let _ = writeln!(out, "        return out;\n    }}\n");
            }
            Some(TypeDef::Enum(e)) if !e.is_plain() => data_converters(out, model, e),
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

/// The names on the wire that `fields` take from a map, those of flattened structs included:
/// what a flattened map leaves to them.
pub(crate) fn wires(model: &Model, fields: &[super::types::Field]) -> Vec<String> {
    let mut out = Vec::new();
    for f in fields {
        match (&f.shape, f.flatten) {
            (Shape::Named(name), true) => {
                if let Some(TypeDef::Struct(s)) = model.type_def(name) {
                    out.extend(wires(model, &s.fields));
                }
            }
            (_, true) => {}
            _ => out.push(f.wire.clone()),
        }
    }
    out
}

/// Writes `fields` of the object `src` into the map `map`: each under its name on the wire, a
/// flattened struct's entries and a flattened map's into the map itself.
fn put_fields(
    out: &mut String,
    model: &Model,
    fields: &[super::types::Field],
    src: &str,
    map: &str,
    indent: &str,
) {
    for f in fields {
        let value = format!("{src}.{}", ident(&f.ident));
        match (&f.shape, f.flatten) {
            (Shape::Map(inner), true) => {
                let _ = writeln!(
                    out,
                    "{indent}if ({value} != null) {{\n{indent}    for (java.util.Map.Entry<String, {}> frus$entry : {value}.entrySet()) {{\n{indent}        {map}.put(frus$entry.getKey(), {});\n{indent}    }}\n{indent}}}",
                    ty(inner, true),
                    encode(inner, "frus$entry.getValue()")
                );
            }
            // A flattened enum of the default tagging (milestone 885): a unit variant is its
            // name, which becomes a key holding null, as `serde` writes it.
            (shape @ Shape::Named(name), true) if matches!(model.type_def(name), Some(TypeDef::Enum(e)) if e.tagging == super::types::Tagging::External) =>
            {
                let _ = writeln!(
                    out,
                    "{indent}if ({value} != null) {{\n{indent}    Object frus$flat = {};\n{indent}    if (frus$flat instanceof String) {{\n{indent}        {map}.put((String) frus$flat, null);\n{indent}    }} else {{\n{indent}        for (java.util.Map.Entry<?, ?> frus$entry : dev.frus.plugin.PluginValues.map(frus$flat, \"\").entrySet()) {{\n{indent}            {map}.put((String) frus$entry.getKey(), frus$entry.getValue());\n{indent}        }}\n{indent}    }}\n{indent}}}",
                    encode(shape, &value)
                );
            }
            (shape, true) => {
                let _ = writeln!(
                    out,
                    "{indent}if ({value} != null) {{\n{indent}    for (java.util.Map.Entry<?, ?> frus$entry : dev.frus.plugin.PluginValues.map({}, \"\").entrySet()) {{\n{indent}        {map}.put((String) frus$entry.getKey(), frus$entry.getValue());\n{indent}    }}\n{indent}}}",
                    encode(shape, &value)
                );
            }
            (shape, false) => {
                let _ = writeln!(
                    out,
                    "{indent}{map}.put({}, {});",
                    quoted(&f.wire),
                    encode(shape, &value)
                );
            }
        }
    }
}

/// Reads `fields` from the map `map` into the object `target`; `at` is a Java expression naming
/// where, `taken` the other keys of the map (a tag) that a flattened map must leave.
#[allow(clippy::too_many_arguments)]
fn take_fields(
    out: &mut String,
    model: &Model,
    fields: &[super::types::Field],
    map: &str,
    target: &str,
    at: &str,
    taken: &[String],
    indent: &str,
) {
    for f in fields {
        let name = ident(&f.ident);
        match (&f.shape, f.flatten) {
            (Shape::Map(inner), true) => {
                let mut known: Vec<String> = taken.to_vec();
                known.extend(wires(model, fields));
                let known: Vec<String> = known.iter().map(|w| quoted(w)).collect();
                let _ = writeln!(
                    out,
                    "{indent}{{\n{indent}    java.util.LinkedHashMap<String, {it}> frus$rest = new java.util.LinkedHashMap<String, {it}>();\n{indent}    java.util.List<String> frus$known = java.util.Arrays.asList({});\n{indent}    for (java.util.Map.Entry<?, ?> frus$entry : {map}.entrySet()) {{\n{indent}        String frus$key = dev.frus.plugin.PluginValues.text(frus$entry.getKey(), {at} + \" (a key)\");\n{indent}        if (!frus$known.contains(frus$key)) {{\n{indent}            frus$rest.put(frus$key, {});\n{indent}        }}\n{indent}    }}\n{indent}    {target}.{name} = frus$rest;\n{indent}}}",
                    known.join(", "),
                    decode(inner, "frus$entry.getValue()", &format!("{at} + \".\" + frus$key")),
                    it = ty(inner, true),
                );
            }
            (shape @ Shape::Named(enum_name), true) if matches!(model.type_def(enum_name), Some(TypeDef::Enum(e)) if e.tagging == super::types::Tagging::External) =>
            {
                // The entry whose key is one of the enum's variants (milestone 885), handed to
                // its decoder as the enum alone is written: the name, or a map of one entry.
                let Some(TypeDef::Enum(e)) = model.type_def(enum_name) else {
                    unreachable!()
                };
                let names: Vec<String> = e.variants.iter().map(|v| quoted(&v.wire)).collect();
                let _ = writeln!(
                    out,
                    "{indent}{{\n{indent}    Object frus$one = null;\n{indent}    for (String frus$name : java.util.Arrays.asList({})) {{\n{indent}        if ({map}.containsKey(frus$name)) {{\n{indent}            Object frus$held = {map}.get(frus$name);\n{indent}            if (frus$held == null) {{\n{indent}                frus$one = frus$name;\n{indent}            }} else {{\n{indent}                java.util.LinkedHashMap<String, Object> frus$entry = new java.util.LinkedHashMap<String, Object>();\n{indent}                frus$entry.put(frus$name, frus$held);\n{indent}                frus$one = frus$entry;\n{indent}            }}\n{indent}            break;\n{indent}        }}\n{indent}    }}\n{indent}    if (frus$one == null) {{\n{indent}        throw new IllegalArgumentException({at} + \": no key names a {enum_name}\");\n{indent}    }}\n{indent}    {target}.{name} = {};\n{indent}}}",
                    names.join(", "),
                    decode(shape, "frus$one", at)
                );
            }
            (shape, true) => {
                // A struct's decoder ignores the entries that are not its own; so does an
                // enum's tagged with `tag`, which reads its tag (and content) from the map.
                let _ = writeln!(out, "{indent}{target}.{name} = {};", decode(shape, map, at));
            }
            (shape, false) => {
                let read = decode(
                    shape,
                    &format!("{map}.get({})", quoted(&f.wire)),
                    &format!("{at} + {}", quoted(&format!(".{}", f.wire))),
                );
                let value = match absent(model, shape) {
                    Some(default) if f.may_be_absent => format!(
                        "{map}.containsKey({}) ? {read} : {default}",
                        quoted(&f.wire)
                    ),
                    _ => read,
                };
                let _ = writeln!(out, "{indent}{target}.{name} = {value};");
            }
        }
    }
}

/// `encodeX` and `decodeX` of an enum whose variants carry data (milestone 881), on the wire
/// as `serde` tags it (see `types::Tagging`).
fn data_converters(out: &mut String, model: &Model, e: &super::types::EnumDef) {
    use super::types::{Tagging, VariantData};
    let name = &e.name;
    const V: &str = "dev.frus.plugin.PluginValues";
    const MAP: &str = "java.util.LinkedHashMap<String, Object>";

    // Encoding: a branch per variant.
    let _ = writeln!(
        out,
        "    static Object encode{name}({name} value) {{\n        if (value == null) return null;"
    );
    for v in &e.variants {
        let class = format!("{name}.{}", v.ident);
        let _ = writeln!(out, "        if (value instanceof {class}) {{");
        if v.data != VariantData::Unit {
            let _ = writeln!(out, "            {class} frus$v = ({class}) value;");
        }
        let wire = quoted(&v.wire);
        // The variant's data as one value, for the forms that hold it under a key.
        let data = |out: &mut String| -> String {
            match &v.data {
                VariantData::Unit => "null".to_string(),
                VariantData::Newtype(shape) => encode(shape, "frus$v.value"),
                VariantData::Tuple(shapes) => {
                    let _ = writeln!(
                        out,
                        "            java.util.ArrayList<Object> frus$data = new java.util.ArrayList<Object>({});",
                        shapes.len()
                    );
                    for (i, shape) in shapes.iter().enumerate() {
                        let _ = writeln!(
                            out,
                            "            frus$data.add({});",
                            encode(shape, &format!("frus$v.value{i}"))
                        );
                    }
                    "frus$data".to_string()
                }
                VariantData::Struct(fields) => {
                    let _ = writeln!(out, "            {MAP} frus$data = new {MAP}();");
                    put_fields(out, model, fields, "frus$v", "frus$data", "            ");
                    "frus$data".to_string()
                }
            }
        };
        match &e.tagging {
            Tagging::Untagged => {
                let held = data(out);
                let _ = writeln!(out, "            return {held};");
            }
            Tagging::External if v.data == VariantData::Unit => {
                let _ = writeln!(out, "            return {wire};");
            }
            Tagging::External => {
                let held = data(out);
                let _ = writeln!(
                    out,
                    "            {MAP} frus$out = new {MAP}();\n            frus$out.put({wire}, {held});\n            return frus$out;"
                );
            }
            Tagging::Adjacent { tag, content } => {
                let held = (v.data != VariantData::Unit).then(|| data(out));
                let _ = writeln!(
                    out,
                    "            {MAP} frus$out = new {MAP}();\n            frus$out.put({}, {wire});",
                    quoted(tag)
                );
                if let Some(held) = held {
                    let _ = writeln!(
                        out,
                        "            frus$out.put({}, {held});",
                        quoted(content)
                    );
                }
                let _ = writeln!(out, "            return frus$out;");
            }
            Tagging::Internal { tag } => {
                let _ = writeln!(
                    out,
                    "            {MAP} frus$out = new {MAP}();\n            frus$out.put({}, {wire});",
                    quoted(tag)
                );
                match &v.data {
                    VariantData::Struct(fields) => {
                        put_fields(out, model, fields, "frus$v", "frus$out", "            ");
                    }
                    VariantData::Newtype(shape) => {
                        let _ = writeln!(
                            out,
                            "            for (java.util.Map.Entry<?, ?> frus$entry : {V}.map({}, \"\").entrySet()) {{\n                frus$out.put((String) frus$entry.getKey(), frus$entry.getValue());\n            }}",
                            encode(shape, "frus$v.value")
                        );
                    }
                    _ => {}
                }
                let _ = writeln!(out, "            return frus$out;");
            }
        }
        let _ = writeln!(out, "        }}");
    }
    let _ = writeln!(
        out,
        "        throw new IllegalArgumentException(\"a {name} of no variant the declaration has: \" + value.getClass().getName());\n    }}\n"
    );

    // Decoding an untagged enum: each variant in turn, the first that reads the value.
    if e.tagging == Tagging::Untagged {
        untagged_decoder(out, model, e);
        return;
    }
    // Decoding: which variant, then its data.
    let _ = writeln!(
        out,
        "    static {name} decode{name}(Object value, String at) {{\n        String frus$wire;\n        Object frus$data;"
    );
    let mut taken: Vec<String> = Vec::new();
    match &e.tagging {
        // Read above, variant by variant.
        Tagging::Untagged => unreachable!("an untagged enum has its own decoder"),
        Tagging::External => {
            let _ = writeln!(
                out,
                "        if (value instanceof String) {{\n            frus$wire = (String) value;\n            frus$data = null;\n        }} else {{\n            java.util.Map<?, ?> frus$map = {V}.map(value, at);\n            if (frus$map.size() != 1) {{\n                throw new IllegalArgumentException(at + \": a {name} is a variant's name, or a map of one entry\");\n            }}\n            java.util.Map.Entry<?, ?> frus$entry = frus$map.entrySet().iterator().next();\n            frus$wire = {V}.text(frus$entry.getKey(), at + \" (the variant)\");\n            frus$data = frus$entry.getValue();\n        }}"
            );
        }
        Tagging::Internal { tag } => {
            taken.push(tag.clone());
            let _ = writeln!(
                out,
                "        java.util.Map<?, ?> frus$map = {V}.map(value, at);\n        frus$wire = {V}.text(frus$map.get({}), at + {});\n        frus$data = frus$map;",
                quoted(tag),
                quoted(&format!(".{tag}"))
            );
        }
        Tagging::Adjacent { tag, content } => {
            let _ = writeln!(
                out,
                "        java.util.Map<?, ?> frus$map = {V}.map(value, at);\n        frus$wire = {V}.text(frus$map.get({}), at + {});\n        frus$data = frus$map.get({});",
                quoted(tag),
                quoted(&format!(".{tag}")),
                quoted(content)
            );
        }
    }
    let _ = writeln!(out, "        switch (frus$wire) {{");
    for v in &e.variants {
        let class = format!("{name}.{}", v.ident);
        let here = format!("at + {}", quoted(&format!(".{}", v.wire)));
        let _ = writeln!(out, "            case {}: {{", quoted(&v.wire));
        match &v.data {
            VariantData::Unit => {
                let _ = writeln!(out, "                return new {class}();");
            }
            VariantData::Newtype(shape) => {
                // Tagged with `tag` alone, the value is the map itself, the tag in it.
                let (from, at) = match &e.tagging {
                    Tagging::Internal { .. } => ("frus$data", "at".to_string()),
                    _ => ("frus$data", here.clone()),
                };
                let _ = writeln!(
                    out,
                    "                return new {class}({});",
                    decode(shape, from, &at)
                );
            }
            VariantData::Tuple(shapes) => {
                let _ = writeln!(
                    out,
                    "                java.util.List<?> frus$list = {V}.list(frus$data, {here});\n                if (frus$list.size() != {n}) {{\n                    throw new IllegalArgumentException({here} + \": {n} values, not \" + frus$list.size());\n                }}",
                    n = shapes.len()
                );
                let values: Vec<String> = shapes
                    .iter()
                    .enumerate()
                    .map(|(i, shape)| {
                        decode(
                            shape,
                            &format!("frus$list.get({i})"),
                            &format!("{here} + \"[{i}]\""),
                        )
                    })
                    .collect();
                let _ = writeln!(
                    out,
                    "                return new {class}({});",
                    values.join(", ")
                );
            }
            VariantData::Struct(fields) => {
                let _ = writeln!(
                    out,
                    "                java.util.Map<?, ?> frus$fields = {V}.map(frus$data, {here});\n                {class} frus$out = new {class}();"
                );
                take_fields(
                    out,
                    model,
                    fields,
                    "frus$fields",
                    "frus$out",
                    &format!("({here})"),
                    &taken,
                    "                ",
                );
                let _ = writeln!(out, "                return frus$out;");
            }
        }
        let _ = writeln!(out, "            }}");
    }
    let _ = writeln!(
        out,
        "            default:\n                throw new IllegalArgumentException(at + \": no {name} \\\"\" + frus$wire + \"\\\"\");\n        }}\n    }}\n"
    );
}

/// `decodeX` of an untagged enum (milestone 885): the variants tried in the order declared, as
/// `serde` tries them, the first that reads the value winning: a unit variant reads null, a
/// tuple a list of its length, a struct a map with its fields.
fn untagged_decoder(out: &mut String, model: &Model, e: &super::types::EnumDef) {
    use super::types::VariantData;
    let name = &e.name;
    const V: &str = "dev.frus.plugin.PluginValues";
    let _ = writeln!(
        out,
        "    static {name} decode{name}(Object value, String at) {{"
    );
    for v in &e.variants {
        let class = format!("{name}.{}", v.ident);
        match &v.data {
            VariantData::Unit => {
                let _ = writeln!(
                    out,
                    "        if (value == null) {{\n            return new {class}();\n        }}"
                );
            }
            VariantData::Newtype(shape) => {
                let _ = writeln!(
                    out,
                    "        try {{\n            return new {class}({});\n        }} catch (IllegalArgumentException frus$no) {{\n        }}",
                    decode(shape, "value", "at")
                );
            }
            VariantData::Tuple(shapes) => {
                let values: Vec<String> = shapes
                    .iter()
                    .enumerate()
                    .map(|(i, shape)| {
                        decode(
                            shape,
                            &format!("frus$list.get({i})"),
                            &format!("at + \"[{i}]\""),
                        )
                    })
                    .collect();
                let _ = writeln!(
                    out,
                    "        try {{\n            java.util.List<?> frus$list = {V}.list(value, at);\n            if (frus$list.size() == {}) {{\n                return new {class}({});\n            }}\n        }} catch (IllegalArgumentException frus$no) {{\n        }}",
                    shapes.len(),
                    values.join(", ")
                );
            }
            VariantData::Struct(fields) => {
                let _ = writeln!(
                    out,
                    "        try {{\n            java.util.Map<?, ?> frus$fields = {V}.map(value, at);\n            {class} frus$out = new {class}();"
                );
                take_fields(
                    out,
                    model,
                    fields,
                    "frus$fields",
                    "frus$out",
                    "at",
                    &[],
                    "            ",
                );
                let _ = writeln!(
                    out,
                    "            return frus$out;\n        }} catch (IllegalArgumentException frus$no) {{\n        }}"
                );
            }
        }
    }
    let _ = writeln!(
        out,
        "        throw new IllegalArgumentException(at + \": no variant of {name} reads it\");\n    }}\n"
    );
}
