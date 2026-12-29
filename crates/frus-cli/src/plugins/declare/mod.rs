// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A plugin declared once** (milestone 864): `frus plugins stubs` reads the plugin's
//! `#[frus::plugin]` trait and writes each native side's typed base from it.
//!
//! - **Android**: a Java abstract class named after the trait, in the package of the
//!   `handler` class, in the first `java` folder. It extends `FrusPlugin`, decodes each call's
//!   arguments and dispatches by name to an abstract method per call (`battery(Answer<Battery>)`)
//!   and per event (`listenBatteryChanges(Emitter<Battery>)`); the plugin's types are classes and
//!   enums nested in it. The handler extends it, so a method it lacks, or one the declaration
//!   lost, is a compile error. Kotlin extends it too.
//! - **iOS and macOS**: a Swift protocol named after the trait, the plugin's types nested in the
//!   `handler` class, and that class's conformance to `FrusPluginHandler` (the dispatch) and to
//!   the protocol: the compiler checks every method is there.
//! - **The web**: a TypeScript declaration file of the handler object's methods and the types,
//!   which a `// @ts-check` script is checked against in an editor or by `tsc`. A script is not
//!   compiled, so the build also looks for each method's name in it and warns.
//!
//! The Rust side (the functions an application calls, and the trait a Rust side implements) is
//! written by the macro itself from the same declaration (`model.rs` is a copy of the macro's
//! reader). A build warns when a plugin's stubs are not what its declaration gives.

pub(crate) mod java;
pub(crate) mod model;
pub(crate) mod swift;
pub(crate) mod ts;
pub(crate) mod types;

use std::path::{Path, PathBuf};

use model::{Declaration, Shape};
use types::TypeDef;

use super::Plugin;

/// A plugin's declaration and the types it uses, read from its sources.
pub(crate) struct Model {
    pub declaration: Declaration,
    /// The plugin's types the declaration reaches, each once, in order of first use.
    pub types: Vec<TypeDef>,
    /// The file declaring it, relative to the crate: `src/lib.rs`.
    pub file: String,
}

impl Model {
    pub(crate) fn name(&self) -> String {
        self.declaration.ident.to_string()
    }

    /// Every shape used, nested ones included, each once, sorted: what each language writes a
    /// converter for.
    pub(crate) fn shapes(&self) -> Vec<Shape> {
        let mut all = Vec::new();
        let mut add = |shape: &Shape| add_shape(shape, &mut all);
        for method in &self.declaration.methods {
            for param in &method.params {
                add(&param.shape);
            }
            add(&method.answer);
        }
        for event in &self.declaration.events {
            add(&event.shape);
        }
        for def in &self.types {
            if let TypeDef::Enum(e) = def {
                add(&Shape::Named(e.name.clone()));
            }
            def.inner_shapes().into_iter().for_each(&mut add);
        }
        all.sort();
        all
    }

    pub(crate) fn type_def(&self, name: &str) -> Option<&TypeDef> {
        self.types.iter().find(|t| t.name() == name)
    }
}

fn add_shape(shape: &Shape, all: &mut Vec<Shape>) {
    if !all.contains(shape) {
        all.push(shape.clone());
    }
    if let Shape::Optional(inner) | Shape::List(inner) | Shape::Map(inner) = shape {
        add_shape(inner, all);
    }
}

/// A parsed source file of the crate.
struct Source {
    /// Relative to the crate, with `/`.
    path: String,
    file: syn::File,
}

/// `path:line:col: message` for an error of `source`.
fn located(path: &str, error: &syn::Error) -> String {
    let at = error.span().start();
    format!("{path}:{}:{}: {error}", at.line, at.column + 1)
}

/// Reads the declaration of the crate at `root` from `src/**/*.rs`: `None` when it has none.
pub(crate) fn read(root: &Path) -> Result<Option<Model>, String> {
    let mut files = Vec::new();
    collect_rs(&root.join("src"), &mut files);
    files.sort();
    let mut sources = Vec::new();
    for file in files {
        let path = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{path}: {e}"))?;
        // A file that does not parse is the compiler's to report; the declaration is elsewhere
        // or the build fails anyway.
        if let Ok(parsed) = syn::parse_file(&text) {
            sources.push(Source { path, file: parsed });
        }
    }
    let mut found: Vec<(&Source, &syn::ItemTrait)> = Vec::new();
    let mut structs: Vec<(&Source, &syn::ItemStruct)> = Vec::new();
    let mut enums: Vec<(&Source, &syn::ItemEnum)> = Vec::new();
    for source in &sources {
        visit(&source.file.items, &mut |item| match item {
            syn::Item::Trait(t) if t.attrs.iter().any(is_plugin_attr) => found.push((source, t)),
            syn::Item::Struct(s) => structs.push((source, s)),
            syn::Item::Enum(e) => enums.push((source, e)),
            _ => {}
        });
    }
    let (source, item) = match found.as_slice() {
        [] => return Ok(None),
        [one] => *one,
        [first, second, ..] => {
            return Err(format!(
                "two plugin declarations, `{}` ({}) and `{}` ({}): a plugin declares its calls \
                 and events in one trait",
                first.1.ident, first.0.path, second.1.ident, second.0.path
            ))
        }
    };
    let declaration = Declaration::read(item).map_err(|e| located(&source.path, &e))?;

    // The types it reaches, through the fields of the structs it names.
    let mut names = declaration.named();
    let mut types: Vec<TypeDef> = Vec::new();
    let mut next = 0;
    while next < names.len() {
        let name = names[next].clone();
        next += 1;
        let mut defs: Vec<(String, Result<TypeDef, String>)> = Vec::new();
        for (src, s) in structs.iter().filter(|(_, s)| s.ident == name) {
            defs.push((
                src.path.clone(),
                types::read_struct(s).map_err(|e| located(&src.path, &e)),
            ));
        }
        for (src, e) in enums.iter().filter(|(_, e)| e.ident == name) {
            defs.push((
                src.path.clone(),
                types::read_enum(e).map_err(|e| located(&src.path, &e)),
            ));
        }
        let def = match defs.len() {
            0 => {
                return Err(format!(
                    "{}: `{name}`, used by the declaration `{}`, is not a struct or an enum of \
                     this crate's src/: a plugin's own types are what the other sides can \
                     write too",
                    source.path, declaration.ident
                ))
            }
            1 => defs.pop().expect("one").1?,
            _ => {
                let at: Vec<String> = defs.iter().map(|(p, _)| p.clone()).collect();
                return Err(format!(
                    "two types named `{name}` ({}): the other sides would not know which; \
                     rename one",
                    at.join(", ")
                ));
            }
        };
        for shape in def.inner_shapes() {
            model::collect_named(shape, &mut names);
        }
        types.push(def);
    }
    resolved(&types).map_err(|e| format!("{}: {e}", source.path))?;
    if let Some(clash) = types.iter().find(|t| declaration.ident == t.name()) {
        return Err(format!(
            "the type `{}` has the declaration's name",
            clash.name()
        ));
    }
    let model = Model {
        declaration,
        types,
        file: source.path.clone(),
    };
    distinct_names(&model).map_err(|e| format!("{}: {e}", source.path))?;
    Ok(Some(model))
}

/// What can be checked only once every type is known (milestones 881 and 885). A field marked
/// `flatten`, and the value of a variant of an enum tagged with `tag` alone, are written as maps
/// merged into another. A struct there lends its fields; an enum (milestone 885) its tag, or
/// for the default tagging its one entry, the variant's name to its data. An untagged enum has
/// no key of its own to merge, so it cannot be flattened, and a variant tagged with `tag` alone
/// holds a struct. The map that takes the entries no field does must be the outer struct's own,
/// and cannot share the outer map with an enum, whose keys it would take; two flattened enums
/// would share it with each other.
fn resolved(types: &[TypeDef]) -> Result<(), String> {
    let kind = |name: &str| types.iter().find(|t| t.name() == name);
    let struct_named = |name: &str, what: &str| -> Result<&types::StructDef, String> {
        match kind(name) {
            Some(TypeDef::Struct(s)) => Ok(s),
            _ => Err(format!(
                "{what}: `{name}` is an enum: what an enum tagged with `tag` alone holds is \
                 written beside the tag, so it must be a struct"
            )),
        }
    };
    // The flattened enums a struct's map holds, its flattened structs' included.
    fn enums_in<'a>(
        types: &'a [TypeDef],
        fields: &'a [types::Field],
        out: &mut Vec<&'a str>,
        depth: usize,
    ) {
        for f in fields.iter().filter(|f| f.flatten) {
            if let Shape::Named(name) = &f.shape {
                match types.iter().find(|t| t.name() == name) {
                    Some(TypeDef::Enum(e)) => out.push(&e.name),
                    Some(TypeDef::Struct(s)) if depth < 16 => {
                        enums_in(types, &s.fields, out, depth + 1)
                    }
                    _ => {}
                }
            }
        }
    }
    let check = |owner: &str, fields: &[types::Field]| -> Result<(), String> {
        for f in fields.iter().filter(|f| f.flatten) {
            let what = format!("`{owner}::{}`", f.ident);
            let Shape::Named(name) = &f.shape else {
                continue;
            };
            match kind(name) {
                Some(TypeDef::Struct(inner)) => {
                    if inner
                        .fields
                        .iter()
                        .any(|g| g.flatten && matches!(g.shape, Shape::Map(_)))
                    {
                        return Err(format!(
                            "{what}: `{name}` flattens a map, which takes the entries no \
                             field does: only the outer struct can have one"
                        ));
                    }
                }
                Some(TypeDef::Enum(e)) if e.tagging == types::Tagging::Untagged => {
                    return Err(format!(
                        "{what}: `{name}` is untagged, so it has no key of its own to merge \
                         into the map; tag it (`tag = \"type\"`) or do not flatten it"
                    ))
                }
                _ => {}
            }
        }
        let mut enums = Vec::new();
        enums_in(types, fields, &mut enums, 0);
        if enums.len() > 1 {
            return Err(format!(
                "`{owner}` flattens two enums ({}): their keys would share one map, and the \
                 other sides could not tell whose each is",
                enums.join(", ")
            ));
        }
        if let Some(e) = enums.first() {
            if fields
                .iter()
                .any(|f| f.flatten && matches!(f.shape, Shape::Map(_)))
            {
                return Err(format!(
                    "`{owner}` flattens the enum `{e}` and a map: the map would take the enum's \
                     keys"
                ));
            }
        }
        Ok(())
    };
    for def in types {
        match def {
            TypeDef::Struct(s) => check(&s.name, &s.fields)?,
            TypeDef::Enum(e) => {
                for v in &e.variants {
                    let what = format!("`{}::{}`", e.name, v.ident);
                    if let (
                        types::Tagging::Internal { .. },
                        types::VariantData::Newtype(Shape::Named(name)),
                    ) = (&e.tagging, &v.data)
                    {
                        struct_named(name, &what)?;
                    }
                    if let types::VariantData::Struct(fields) = &v.data {
                        check(&format!("{}::{}", e.name, v.ident), fields)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Refuses two Rust names another language spells alike (`level_2` and `level2` are both
/// `level2` in Java and Swift, `foo_bar` and `_foo_bar` both `fooBar`), and two fields or
/// variants with one name on the wire.
fn distinct_names(model: &Model) -> Result<(), String> {
    fn once<'a>(
        what: &str,
        names: impl IntoIterator<Item = (String, &'a str)>,
    ) -> Result<(), String> {
        let mut seen: Vec<(String, &str)> = Vec::new();
        for (spelt, rust) in names {
            if let Some((_, first)) = seen.iter().find(|(s, _)| *s == spelt) {
                return Err(format!(
                    "{what}: `{first}` and `{rust}` are both `{spelt}` on another side; rename one"
                ));
            }
            seen.push((spelt, rust));
        }
        Ok(())
    }
    let d = &model.declaration;
    // The handler's methods, in Java and Swift (one spelling: lowerCamelCase).
    let mut methods: Vec<(String, &str)> = Vec::new();
    for m in &d.methods {
        methods.push((java::ident(&m.name), &m.name));
        once(
            &format!("the parameters of `{}`", m.name),
            m.params
                .iter()
                .map(|p| (java::ident(&p.name), p.name.as_str())),
        )?;
        once(
            &format!("the parameters of `{}` in Swift", m.name),
            m.params
                .iter()
                .map(|p| (swift::ident(&p.name), p.name.as_str())),
        )?;
    }
    for e in &d.events {
        let camel = model::upper_camel(&e.name);
        methods.push((format!("listen{camel}"), &e.name));
        methods.push((format!("cancel{camel}"), &e.name));
    }
    once("the declaration's functions", methods)?;
    once(
        "the declaration's events on the wire",
        d.events.iter().map(|e| (e.name.clone(), e.name.as_str())),
    )?;
    let fields_once = |owner: &str, fields: &[types::Field]| -> Result<(), String> {
        let what = format!("the fields of `{owner}`");
        once(
            &what,
            fields
                .iter()
                .map(|f| (java::ident(&f.ident), f.ident.as_str())),
        )?;
        once(
            &what,
            fields
                .iter()
                .map(|f| (swift::ident(&f.ident), f.ident.as_str())),
        )?;
        // A flattened field has no name of its own on the wire.
        once(
            &format!("{what} (on the wire)"),
            fields
                .iter()
                .filter(|f| !f.flatten)
                .map(|f| (f.wire.clone(), f.ident.as_str())),
        )
    };
    for def in &model.types {
        match def {
            TypeDef::Struct(s) => fields_once(&s.name, &s.fields)?,
            TypeDef::Enum(e) => {
                for v in &e.variants {
                    if let types::VariantData::Struct(fields) = &v.data {
                        fields_once(&format!("{}::{}", e.name, v.ident), fields)?;
                    }
                    // Java nests a class per variant in a class named after the enum, and a
                    // class cannot be named like the one it is in.
                    if !e.is_plain() && v.ident == e.name {
                        return Err(format!(
                            "`{0}::{0}`: a variant named like its enum is a class nested in a \
                             class of the same name in Java, which it refuses; rename one",
                            e.name
                        ));
                    }
                }
                let what = format!("the variants of `{}`", e.name);
                once(
                    &what,
                    e.variants
                        .iter()
                        .map(|v| (java::constant(&v.ident), v.ident.as_str())),
                )?;
                once(
                    &what,
                    e.variants
                        .iter()
                        .map(|v| (swift::lower_camel_variant(&v.ident), v.ident.as_str())),
                )?;
                once(
                    &format!("{what} (on the wire)"),
                    e.variants
                        .iter()
                        .map(|v| (v.wire.clone(), v.ident.as_str())),
                )?;
            }
        }
    }
    Ok(())
}

/// `#[frus::plugin]` or `#[plugin]` (imported).
fn is_plugin_attr(attr: &syn::Attribute) -> bool {
    let segments: Vec<String> = attr
        .path()
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    matches!(
        segments
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["plugin"] | ["frus", "plugin"]
    )
}

/// Calls `f` on every item, inside inline modules too.
fn visit<'a>(items: &'a [syn::Item], f: &mut impl FnMut(&'a syn::Item)) {
    for item in items {
        f(item);
        if let syn::Item::Mod(module) = item {
            if let Some((_, inner)) = &module.content {
                visit(inner, f);
            }
        }
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// One file a declaration gives: where, and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stub {
    /// Relative to the plugin's crate, with `/`.
    pub path: String,
    pub text: String,
    /// The platform, for messages: `Android`.
    pub side: &'static str,
}

/// The first lines of every generated file (behind each language's comment).
pub(crate) fn header(model: &Model) -> Vec<String> {
    vec![
        format!(
            "Generated by `frus plugins stubs` from the declaration `{}` ({}).",
            model.name(),
            model.file
        ),
        "Do not edit it: change the declaration; `frus build`, `frus run` or `frus plugins stubs` writes it again.".into(),
    ]
}

/// `line` cut at spaces into lines of at most `width` characters (a longer word stays whole).
pub(crate) fn wrap(line: &str, width: usize) -> Vec<String> {
    if line.chars().count() <= width {
        return vec![line.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    out.push(current);
    out
}

/// Every line of `lines` wrapped to `width`.
pub(crate) fn wrapped(lines: &[String], width: usize) -> Vec<String> {
    lines.iter().flat_map(|line| wrap(line, width)).collect()
}

/// The stubs `plugin`'s declaration gives, by its tables: Java where it has an Android handler,
/// Swift where it has an Apple one, TypeScript where it has a web one.
pub(crate) fn stubs(plugin: &Plugin, model: &Model) -> Result<Vec<Stub>, String> {
    let mut out = Vec::new();
    let name = model.name();
    if let Some(handler) = &plugin.android.handler {
        let Some(folder) = plugin.android.java.first() else {
            return Err(format!(
                "{}: the declaration's Java goes in a `java` folder; add `java = \
                 [\"android/java\"]` to [package.metadata.frus.plugin.android] (a Kotlin \
                 handler extends it as well)",
                plugin.name
            ));
        };
        let package = handler.rsplit_once('.').map(|(p, _)| p).unwrap_or("");
        let mut path = relative(&plugin.root, folder);
        for part in package.split('.').filter(|p| !p.is_empty()) {
            path.push('/');
            path.push_str(part);
        }
        out.push(Stub {
            path: format!("{path}/{name}.java"),
            text: java::generate(model, package),
            side: "Android",
        });
    }
    // Swift: iOS compiles `apple`'s folders and `ios`'s, macOS `apple`'s and `macos`'s. The
    // stub goes in one folder each platform compiles: `apple`'s first when it has one (both
    // compile it), else the platform's own; one file per folder, for that platform's handler.
    let mut swift_stubs: Vec<(String, &String)> = Vec::new();
    for own in [&plugin.ios, &plugin.macos] {
        let Some(handler) = own.handler.as_ref().or(plugin.apple.handler.as_ref()) else {
            continue;
        };
        let Some(folder) = plugin.apple.swift.first().or(own.swift.first()) else {
            continue;
        };
        let folder = relative(&plugin.root, folder);
        match swift_stubs.iter().find(|(f, _)| *f == folder) {
            Some((_, other)) if *other != handler => {
                return Err(format!(
                    "{}: iOS and macOS compile `{folder}` with different handlers ({other}, \
                     {handler}); the declaration's Swift is written for one: give each \
                     platform its own `swift` folder",
                    plugin.name
                ))
            }
            Some(_) => {}
            None => swift_stubs.push((folder, handler)),
        }
    }
    let any_handler = [&plugin.apple, &plugin.ios, &plugin.macos]
        .iter()
        .any(|a| a.handler.is_some());
    if any_handler && swift_stubs.is_empty() {
        return Err(format!(
            "{}: the declaration's Swift goes in a `swift` folder; add `swift = [\"apple\"]` \
             to [package.metadata.frus.plugin.apple]",
            plugin.name
        ));
    }
    for (folder, handler) in swift_stubs {
        out.push(Stub {
            path: format!("{folder}/{name}.swift"),
            text: swift::generate(model, handler),
            side: "iOS and macOS",
        });
    }
    if let Some(handler) = &plugin.web.handler {
        let folder = plugin
            .web
            .scripts
            .iter()
            .find(|s| !s.contains("://"))
            .and_then(|s| s.rsplit_once('/').map(|(dir, _)| dir.to_string()))
            .unwrap_or_else(|| "web".to_string());
        out.push(Stub {
            path: format!("{folder}/{name}.d.ts"),
            text: ts::generate(model, handler),
            side: "the web",
        });
    }
    Ok(out)
}

fn relative(root: &Path, path: &Path) -> String {
    let path = if path.is_absolute() {
        path.strip_prefix(root).unwrap_or(path)
    } else {
        path
    };
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// Line endings as written: a checkout may have turned `\n` into `\r\n`.
fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// The stubs of `stubs` missing or different on disk.
pub(crate) fn stale<'a>(plugin: &Plugin, stubs: &'a [Stub]) -> Vec<&'a Stub> {
    stubs
        .iter()
        .filter(|stub| {
            std::fs::read_to_string(plugin.root.join(&stub.path))
                .map(|text| !same_text(&text, &stub.text))
                .unwrap_or(true)
        })
        .collect()
}

/// The methods and events a plugin's scripts do not mention: a script is not compiled, so the
/// build looks for each name in it (`battery(`, `battery:`, `"battery_changes"`).
pub(crate) fn missing_in_scripts(plugin: &Plugin, model: &Model) -> Vec<String> {
    let mut text = String::new();
    for script in plugin.web.scripts.iter().filter(|s| !s.contains("://")) {
        text.push_str(&std::fs::read_to_string(plugin.root.join(script)).unwrap_or_default());
    }
    let mut missing = Vec::new();
    for method in &model.declaration.methods {
        let name = method.name.clone();
        let found = [
            format!("{name}("),
            format!("{name}:"),
            format!("\"{name}\""),
            format!("'{name}'"),
        ]
        .iter()
        .any(|form| text.contains(form.as_str()));
        if !found {
            missing.push(format!("the method `{name}`"));
        }
    }
    for event in &model.declaration.events {
        let name = event.name.clone();
        if !(text.contains(&format!("\"{name}\""))
            || text.contains(&format!("'{name}'"))
            || text.contains(&format!("`{name}`")))
        {
            missing.push(format!("the event `{name}`"));
        }
    }
    missing
}

/// Writes the stubs of `stubs` that are missing or not what the declaration gives, and returns
/// them.
pub(crate) fn write_stale<'a>(plugin: &Plugin, stubs: &'a [Stub]) -> Result<Vec<&'a Stub>, String> {
    let stale = stale(plugin, stubs);
    for stub in &stale {
        let path = plugin.root.join(&stub.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", stub.path))?;
        }
        std::fs::write(&path, &stub.text).map_err(|e| format!("{}: {e}", stub.path))?;
    }
    Ok(stale)
}

/// `path (side), path (side)`: the stubs written, for a message.
pub(crate) fn listed(stubs: &[&Stub]) -> String {
    stubs
        .iter()
        .map(|s| format!("{} ({})", s.path, s.side))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a build did, and has to say, about the plugins' declarations (milestone 882).
#[derive(Default)]
pub(crate) struct Followed {
    /// The stubs written again, a line per plugin.
    pub written: Vec<String>,
    /// What does not follow its declaration and was not written: a downloaded plugin's stale
    /// stubs, a web script without a declared name, a declaration that cannot be read.
    pub warnings: Vec<String>,
}

/// Brings the plugins' native sides to their declarations before a build. The stubs of a
/// plugin whose sources are the developer's (`Plugin::local`) are written again where they are
/// not what the declaration gives (milestone 882): a changed declaration needs no `frus plugins
/// stubs`. A downloaded plugin cannot be written to: its stale stubs are warned about
/// (milestone 864), as is a web script without a declared name. The compilers judge the Java
/// and the Swift that extend the stubs.
pub(crate) fn follow(plugins: &[Plugin]) -> Followed {
    let mut out = Followed::default();
    for plugin in plugins {
        let model = match read(&plugin.root) {
            Ok(Some(model)) => model,
            Ok(None) => continue,
            Err(error) => {
                out.warnings
                    .push(format!("{}: {error}", super::who(plugin)));
                continue;
            }
        };
        match stubs(plugin, &model) {
            Ok(stubs) if plugin.local => match write_stale(plugin, &stubs) {
                Ok(written) if !written.is_empty() => out.written.push(format!(
                    "{}: wrote {} from its declaration `{}`.",
                    super::who(plugin),
                    listed(&written),
                    model.name()
                )),
                Ok(_) => {}
                Err(error) => out.warnings.push(format!(
                    "{}: could not write the stubs of its declaration `{}`: {error}",
                    super::who(plugin),
                    model.name()
                )),
            },
            Ok(stubs) => {
                let stale = stale(plugin, &stubs);
                if !stale.is_empty() {
                    let paths: Vec<&str> = stale.iter().map(|s| s.path.as_str()).collect();
                    out.warnings.push(format!(
                        "{}: {} {} not what the declaration `{}` gives: run `frus plugins \
                         stubs` in {}",
                        super::who(plugin),
                        paths.join(", "),
                        if paths.len() == 1 { "is" } else { "are" },
                        model.name(),
                        plugin.root.display()
                    ));
                }
            }
            Err(error) => out.warnings.push(error),
        }
        if plugin.web.handler.is_some() {
            let missing = missing_in_scripts(plugin, &model);
            if !missing.is_empty() {
                out.warnings.push(format!(
                    "{}: its web script does not mention {}, which the declaration `{}` has",
                    super::who(plugin),
                    missing.join(", "),
                    model.name()
                ));
            }
        }
    }
    out
}

/// `frus plugins stubs [--check]`: writes (or checks) the stubs of the plugin crate here.
pub(crate) fn command(check: bool) -> Result<std::process::ExitCode, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let plugin = this_crate(&here)?;
    let Some(model) = read(&plugin.root)? else {
        return Err(format!(
            "{} declares no plugin: put `#[frus::plugin]` on a trait of its calls and events \
             (`frus help plugins`)",
            plugin.name
        ));
    };
    let stubs = stubs(&plugin, &model)?;
    if stubs.is_empty() {
        println!(
            "{}: no Android, Apple or web `handler` in its tables: nothing to write (its Rust \
             side comes from the macro).",
            plugin.name
        );
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let stale = stale(&plugin, &stubs);
    if check {
        if stale.is_empty() {
            println!(
                "{}: the stubs are what the declaration `{}` gives.",
                plugin.name,
                model.name()
            );
            return Ok(std::process::ExitCode::SUCCESS);
        }
        for stub in &stale {
            eprintln!("out of date: {} ({})", stub.path, stub.side);
        }
        return Err("run `frus plugins stubs` to write them".into());
    }
    for stub in &stubs {
        let path = plugin.root.join(&stub.path);
        let written = stale.iter().any(|s| s.path == stub.path);
        if written {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", stub.path))?;
            }
            std::fs::write(&path, &stub.text).map_err(|e| format!("{}: {e}", stub.path))?;
        }
        println!(
            "{} {} ({})",
            if written { "wrote    " } else { "unchanged" },
            stub.path,
            stub.side
        );
    }
    if plugin.web.handler.is_some() {
        let missing = missing_in_scripts(&plugin, &model);
        if !missing.is_empty() {
            eprintln!(
                "warning: the web script does not mention {}",
                missing.join(", ")
            );
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// The package whose `Cargo.toml` is here or above, with its tables.
pub(crate) fn this_crate(here: &Path) -> Result<Plugin, String> {
    let manifest = here
        .ancestors()
        .map(|dir| dir.join("Cargo.toml"))
        .find(|m| {
            std::fs::read_to_string(m)
                .is_ok_and(|text| text.lines().any(|l| l.trim() == "[package]"))
        })
        .ok_or("no Cargo.toml of a package here or above: run it in the plugin's folder")?;
    let output = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(&manifest)
        .output()
        .map_err(|e| format!("could not run cargo: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed:\n{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let metadata = crate::json::parse(&String::from_utf8_lossy(&output.stdout))
        .map_err(|e| format!("cargo metadata wrote what is not JSON: {e}"))?;
    let packages = metadata
        .get("packages")
        .and_then(crate::json::Value::as_array)
        .ok_or("cargo metadata lists no packages")?;
    let package = packages
        .iter()
        .find(|p| {
            p.get("manifest_path")
                .and_then(crate::json::Value::as_str)
                .is_some_and(|m| super::same_path(Path::new(m), &manifest))
        })
        .ok_or_else(|| format!("cargo metadata does not list {}", manifest.display()))?;
    let text = |key: &str| {
        package
            .get(key)
            .and_then(crate::json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let root = manifest.parent().map(Path::to_path_buf).unwrap_or_default();
    match package
        .get("metadata")
        .and_then(|m| m.get("frus"))
        .and_then(|f| f.get("plugin"))
    {
        // Every feature's tables: the stubs do not depend on what an application turns on.
        Some(table) => super::parse(
            &text("name"),
            &text("version"),
            &root,
            false,
            table,
            &|_| true,
        ),
        None => Ok(Plugin {
            name: text("name"),
            version: text("version"),
            root,
            ..Plugin::default()
        }),
    }
}

#[cfg(test)]
mod tests;
