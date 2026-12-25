// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus env build` (milestone 1012): a crate of the application's own, `packages/env`, that
//! reads every key of its `.env` files, typed and obfuscated.
//!
//! The keys are those the builds read: every declared flavor's (its `.env.<flavor>`, the shared
//! `.env`, its `defines`), or the plain build's when the application declares none. A key every
//! build gives is a `&'static str`; one some build lacks is an `Option<&'static str>`, `None`
//! there. The crate holds no value: it is a `#[frus::env(obfuscate)]` struct, which the build
//! fills from the same defines as every other, encrypted in the binary. So it can be committed,
//! and written again only when a key comes or goes, not when a value changes.
//!
//! Beside the struct, an enum of the keys reads one by name (`env::value(env::Key::ApiUrl)`),
//! and `env::FLAVOR` is the flavor the application was built as.

use std::path::Path;

use crate::cargo::Mode;
use crate::project::Project;
use crate::variant::Variant;

/// The crate's name, and its folder's under `packages/`, unless `--output-dir` names another.
pub(crate) const PACKAGE: &str = "env";

/// The folder the crate is written in, under the project.
const PACKAGES: &str = "packages";

/// The manifest's table that marks a crate as this command's: the application and the
/// commands that look for one pass it by, and `frus env` reads its struct.
pub(crate) const MARKER: &str = "[package.metadata.frus.env]";

/// Whether a manifest is one this command wrote.
pub(crate) fn is_generated(manifest: &str) -> bool {
    manifest.lines().any(|line| line.trim() == MARKER)
}

/// Rust's keywords, strict, reserved and of the 2024 edition: no field is named by one.
const KEYWORDS: [&str; 52] = [
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

/// The names a crate of the application's cannot take: the standard library's own crates.
const TAKEN: [&str; 6] = ["std", "core", "alloc", "proc_macro", "test", "frus"];

/// Whether `name` can be the crate's name (and its folder's): what cargo takes, and what code
/// can write as a path (`use env::Key;`).
pub(crate) fn check_package_name(name: &str) -> Result<(), String> {
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return Err(format!(
            "`{name}` is no crate name: letters, digits, `_` and `-`, starting with a letter"
        ));
    }
    let path = name.replace('-', "_");
    if KEYWORDS.contains(&path.as_str()) || TAKEN.contains(&path.as_str()) {
        return Err(format!(
            "`{name}` is taken (a keyword of Rust, or a crate every program sees): name another"
        ));
    }
    Ok(())
}

/// One key of the crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    /// As the `.env` files write it.
    pub name: String,
    /// The struct's field: `api_url`.
    pub field: String,
    /// The enum's variant: `ApiUrl`.
    pub variant: String,
    /// The builds that do not give it, by label (`dev`); empty: every build gives it.
    pub missing_from: Vec<String>,
}

impl Key {
    fn required(&self) -> bool {
        self.missing_from.is_empty()
    }
}

/// The words of a key: split at `_` and where small letters turn to capitals, in small letters.
/// `API_URL`, `apiUrl` and `ApiURL` are all `api`, `url`.
fn words(key: &str) -> Vec<String> {
    let chars: Vec<char> = key.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
            continue;
        }
        let before = i.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i + 1).copied();
        let starts = c.is_ascii_uppercase()
            && !word.is_empty()
            && (before.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                || (before.is_some_and(|b| b.is_ascii_uppercase())
                    && after.is_some_and(|a| a.is_ascii_lowercase())));
        if starts {
            words.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The field a key is read into: its words in small letters, joined by `_`.
fn field_name(key: &str) -> Option<String> {
    let words = words(key);
    if words.is_empty() {
        return None;
    }
    let name = words.join("_");
    Some(if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("key_{name}")
    } else if KEYWORDS.contains(&name.as_str()) {
        format!("{name}_value")
    } else {
        name
    })
}

/// The enum's variant for a key: its words, each with a capital.
fn variant_name(key: &str) -> Option<String> {
    let words = words(key);
    if words.is_empty() {
        return None;
    }
    let name: String = words
        .iter()
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect();
    Some(if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("Key{name}")
    } else if name == "Self" {
        "SelfValue".to_string()
    } else {
        name
    })
}

/// The crate's keys, from the keys each build gives, `(label, keys)` in build order: in the
/// order they first come, each named for the code.
pub(crate) fn keys(builds: &[(String, Vec<String>)]) -> Result<Vec<Key>, String> {
    let mut names: Vec<&str> = Vec::new();
    for (_, given) in builds {
        for key in given {
            if !names.contains(&key.as_str()) {
                names.push(key);
            }
        }
    }
    let mut keys: Vec<Key> = Vec::new();
    for name in names {
        let (Some(field), Some(variant)) = (field_name(name), variant_name(name)) else {
            return Err(format!(
                "the key `{name}` has no letter or digit to name a field by: rename it"
            ));
        };
        for other in &keys {
            if other.name.eq_ignore_ascii_case(name) {
                return Err(format!(
                    "the keys `{}` and `{name}` differ only in capitals, and Windows reads the \
                     variables of a build without them: rename one",
                    other.name
                ));
            }
            if other.field == field || other.variant == variant {
                return Err(format!(
                    "the keys `{}` and `{name}` are both read as `{field}`: rename one",
                    other.name
                ));
            }
        }
        let missing_from = builds
            .iter()
            .filter(|(_, given)| !given.iter().any(|k| k == name))
            .map(|(label, _)| label.clone())
            .collect();
        keys.push(Key {
            name: name.to_string(),
            field,
            variant,
            missing_from,
        });
    }
    Ok(keys)
}

/// A string as a Rust (and TOML basic) string literal's inside.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `src/lib.rs` of the crate.
pub(crate) fn lib_text(app: &str, lib: &str, keys: &[Key], builds: &[String]) -> String {
    let mut text = format!(
        "// Written by `frus env build` from the .env files of {app}: run it again when a key comes\n\
         // or goes, rather than edit this file. It holds no value: the build gives them.\n\
         \n\
         //! The keys of {app}'s `.env` files, typed and obfuscated.\n\
         //!\n\
         //! ```ignore\n\
         //! let url: &str = {lib}::get().{first};\n\
         //! let same = {lib}::value({lib}::Key::{variant});\n\
         //! ```\n\
         //!\n\
         //! Each value is the one the build reads, the later winning: the flavor's `defines`,\n\
         //! `.env`, `.env.<flavor>`, `--define-from-file`, `--define`. It is stored encrypted in the\n\
         //! binary and decrypted on first access, so `strings` does not find it; this is\n\
         //! obfuscation, not secrecy, and a real secret belongs on a server.\n",
        first = keys[0].field,
        variant = keys[0].variant,
    );
    let builds_said = builds.join(", ");
    text.push_str(&format!(
        "//!\n//! Read from the builds: {builds_said}. A key one of them lacks is an `Option`.\n"
    ));
    text.push_str(
        "\n/// Every value of the build, read once: [`get`].\n\
         #[frus::env(obfuscate)]\n\
         pub struct Env {\n",
    );
    for key in keys {
        text.push_str(&format!("    /// `{}`", key.name));
        if key.required() {
            text.push_str(".\n");
        } else {
            text.push_str(&format!(
                ": `None` in the build of {}, which does not give it.\n",
                key.missing_from.join(", ")
            ));
        }
        text.push_str(&format!("    #[key(\"{}\")]\n", escaped(&key.name)));
        let ty = if key.required() {
            "&'static str"
        } else {
            "Option<&'static str>"
        };
        text.push_str(&format!("    pub {}: {ty},\n", key.field));
    }
    text.push_str("}\n");

    text.push_str(
        "\nimpl Env {\n\
         \x20   /// The value of `key`; `None` when the build does not give it.\n\
         \x20   pub fn value(&self, key: Key) -> Option<&'static str> {\n\
         \x20       match key {\n",
    );
    for key in keys {
        let value = if key.required() {
            format!("Some(self.{})", key.field)
        } else {
            format!("self.{}", key.field)
        };
        text.push_str(&format!("            Key::{} => {value},\n", key.variant));
    }
    text.push_str("        }\n    }\n}\n");

    text.push_str(
        "\n/// Every key of the `.env` files, to read one by name.\n\
         #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\n\
         pub enum Key {\n",
    );
    for key in keys {
        text.push_str(&format!("    /// `{}`.\n    {},\n", key.name, key.variant));
    }
    text.push_str("}\n\nimpl Key {\n    /// Every key, in the order of the files.\n");
    text.push_str(&format!("    pub const ALL: [Key; {}] = [\n", keys.len()));
    for key in keys {
        text.push_str(&format!("        Key::{},\n", key.variant));
    }
    text.push_str(
        "    ];\n\n\
         \x20   /// The key as the `.env` files write it.\n\
         \x20   pub const fn name(self) -> &'static str {\n\
         \x20       match self {\n",
    );
    for key in keys {
        text.push_str(&format!(
            "            Key::{} => \"{}\",\n",
            key.variant,
            escaped(&key.name)
        ));
    }
    text.push_str(
        "        }\n    }\n\n\
         \x20   /// The key the `.env` files write as `name`.\n\
         \x20   pub fn from_name(name: &str) -> Option<Key> {\n\
         \x20       Key::ALL.into_iter().find(|key| key.name() == name)\n\
         \x20   }\n\
         }\n\
         \n\
         /// Every value of the build, read once.\n\
         pub fn get() -> &'static Env {\n\
         \x20   Env::get()\n\
         }\n\
         \n\
         /// The value of `key`; `None` when the build does not give it.\n\
         pub fn value(key: Key) -> Option<&'static str> {\n\
         \x20   Env::get().value(key)\n\
         }\n\
         \n\
         /// The flavor the application was built as (`frus run --flavor dev`: `Some(\"dev\")`);\n\
         /// `None` for a build without one.\n\
         pub const FLAVOR: Option<&str> = match option_env!(\"FRUS_FLAVOR\") {\n\
         \x20   Some(flavor) if !flavor.is_empty() => Some(flavor),\n\
         \x20   _ => None,\n\
         };\n",
    );
    text
}

/// The `frus` dependency of the application's manifest, as the crate writes it: the same
/// source (a version, a path made relative to the crate, a git repository, the workspace's),
/// with no default feature, so the crate adds nothing to what the application builds.
pub(crate) fn frus_dependency(manifest: &str) -> Option<String> {
    let mut section = String::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if section == "dependencies" {
            if key == "frus" {
                if value.starts_with('"') {
                    pairs.push(("version".to_string(), value.to_string()));
                } else {
                    // An inline table; anything else is no form this reads.
                    let (inner, _) = value.strip_prefix('{')?.rsplit_once('}')?;
                    pairs.extend(inline_pairs(inner));
                }
            } else if let Some(dotted) = key.strip_prefix("frus.") {
                pairs.push((dotted.trim().to_string(), value.to_string()));
            }
        } else if section == "dependencies.frus" {
            pairs.push((key.to_string(), value.to_string()));
        }
    }
    let mut kept = Vec::new();
    let mut workspace = false;
    for (key, value) in pairs {
        let value = value
            .split(" #")
            .next()
            .unwrap_or(&value)
            .trim()
            .to_string();
        match key.as_str() {
            "version" | "git" | "branch" | "tag" | "rev" | "registry" => {
                kept.push(format!("{key} = {value}"));
            }
            "path" => {
                let path = toml_string(&value)?;
                let absolute = is_absolute(&path);
                let path = if absolute {
                    path
                } else {
                    format!("../../{path}")
                };
                kept.push(format!("path = \"{}\"", escaped(&path)));
            }
            "workspace" if value == "true" => workspace = true,
            _ => {}
        }
    }
    if workspace {
        // The workspace's own entry says where frus comes from; its default features are
        // the workspace's to say.
        return Some("frus = { workspace = true }".to_string());
    }
    if kept.is_empty() {
        return None;
    }
    kept.push("default-features = false".to_string());
    Some(format!("frus = {{ {} }}", kept.join(", ")))
}

/// Whether a manifest's path is absolute, on whatever system reads it: `/…`, a drive (`D:\…`,
/// `D:/…`) or a share (`\\host\…`). None of them is made relative to the crate.
fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive || path.starts_with('/') || path.starts_with("\\\\") || Path::new(path).is_absolute()
}

/// The text of a TOML string as the manifest writes it: a basic string (`"D:\\apps"`, its
/// escapes read) or a literal one (`'D:\apps'`, as written).
fn toml_string(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if let Some(literal) = raw.strip_prefix('\'') {
        return literal.strip_suffix('\'').map(str::to_string);
    }
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next()? {
            'n' => text.push('\n'),
            't' => text.push('\t'),
            'r' => text.push('\r'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                text.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            other => text.push(other),
        }
    }
    Some(text)
}

/// The `key = value` pairs of an inline table's inside, split at the commas outside strings and
/// brackets.
fn inline_pairs(inner: &str) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in inner.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' && q == '"' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
        .into_iter()
        .filter_map(|part| {
            let (key, value) = part.split_once('=')?;
            Some((key.trim().to_string(), value.trim().to_string()))
        })
        .collect()
}

/// The crate's `Cargo.toml`.
pub(crate) fn manifest_text(name: &str, app: &str, frus: &str) -> String {
    format!(
        "# Written by `frus env build` from the .env files of {app}: run it again when a key comes\n\
         # or goes, rather than edit this file. It holds no value: the build gives them.\n\
         [package]\n\
         name = \"{name}\"\n\
         version = \"1.0.0\"\n\
         edition = \"2021\"\n\
         publish = false\n\
         description = \"The keys of the .env files of {app}, typed and obfuscated.\"\n\
         \n\
         # Marks the crate as written by `frus env build`, which writes it again.\n\
         {MARKER}\n\
         generated = true\n\
         \n\
         [dependencies]\n\
         {frus}\n"
    )
}

/// The crate's `README.md`.
fn readme_text(name: &str, lib: &str, keys: &[Key]) -> String {
    let mut text = format!(
        "# {name}\n\n\
         The keys of the application's `.env` files, written by `frus env build`. Run it again\n\
         when a key comes or goes; a value that changes needs nothing, the build reads it.\n\n\
         ```rust\n\
         let url: &str = {lib}::get().{field};\n\
         let same = {lib}::value({lib}::Key::{variant});\n\
         ```\n\n\
         | Key | Field | Type |\n\
         | --- | --- | --- |\n",
        field = keys[0].field,
        variant = keys[0].variant,
    );
    for key in keys {
        let ty = if key.required() {
            "`&'static str`".to_string()
        } else {
            format!(
                "`Option<&'static str>` (`None` in {})",
                key.missing_from.join(", ")
            )
        };
        text.push_str(&format!("| `{}` | `{}` | {ty} |\n", key.name, key.field));
    }
    text.push_str(
        "\nThe crate holds no value, so it is committed. The values are stored encrypted in the\n\
         binary and decrypted on first access: obfuscation, not secrecy.\n",
    );
    text
}

/// `frus env build`: writes the crate, makes it a dependency of the application, says what was
/// done.
pub(crate) fn build(project: &Project, here: &Path, name: &str) -> Result<Vec<String>, String> {
    check_package_name(name)?;
    let lib = name.replace('-', "_");
    if lib == project.package.replace('-', "_") {
        return Err(format!(
            "`{name}` is the application's own name: name the crate another with --output-dir"
        ));
    }
    let flavors: Vec<Option<String>> = if project.flavors.is_empty() {
        vec![None]
    } else {
        project
            .flavors
            .iter()
            .map(|f| Some(f.name.clone()))
            .collect()
    };
    let mut said = Vec::new();
    let mut builds = Vec::new();
    for flavor in &flavors {
        let mut one = project.clone();
        let variant = Variant {
            flavor: flavor.clone(),
            ..Variant::default()
        };
        variant.apply(Mode::Release, &mut one, here)?;
        let label = match flavor {
            Some(name) => name.clone(),
            None => "the build without a flavor".to_string(),
        };
        let keys = one.variant.defines.iter().map(|(k, _)| k.clone()).collect();
        builds.push((label, keys));
    }
    let keys = keys(&builds)?;
    if keys.is_empty() {
        return Err(
            "no key to build from: write .env (every build) or .env.<flavor> (one flavor); \
             `frus env init` writes .env.example to copy"
                .to_string(),
        );
    }
    let dir = project.root.join(PACKAGES).join(name);
    let manifest_path = dir.join("Cargo.toml");
    let shown = format!("{PACKAGES}/{name}");
    if let Ok(text) = std::fs::read_to_string(&manifest_path) {
        if !is_generated(&text) {
            return Err(format!(
                "{shown} is there and frus env build did not write it: name the crate another \
                 with --output-dir"
            ));
        }
    } else if dir.exists() && std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!(
            "{shown} is there and frus env build did not write it: name the crate another with \
             --output-dir"
        ));
    }
    let app_manifest = std::fs::read_to_string(project.root.join("Cargo.toml"))
        .map_err(|e| format!("Cargo.toml: {e}"))?;
    let frus = match frus_dependency(&app_manifest) {
        Some(frus) => frus,
        None => {
            let version: Vec<&str> = env!("CARGO_PKG_VERSION").split('.').collect();
            let frus = format!(
                "frus = {{ version = \"{}.{}\", default-features = false }}",
                version[0], version[1]
            );
            said.push(format!(
                "Cargo.toml's frus dependency is not one this command reads: the crate depends \
                 on `{frus}`; write it as the application's if it differs."
            ));
            frus
        }
    };
    let labels: Vec<String> = builds.iter().map(|(label, _)| label.clone()).collect();
    let lib_rs = lib_text(&project.package, &lib, &keys, &labels);
    std::fs::create_dir_all(dir.join("src")).map_err(|e| format!("{shown}: {e}"))?;
    let write = |path: &Path, text: String| {
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    write(&manifest_path, manifest_text(name, &project.package, &frus))?;
    write(&dir.join("src").join("lib.rs"), lib_rs)?;
    write(&dir.join("README.md"), readme_text(name, &lib, &keys))?;
    let required = keys.iter().filter(|k| k.required()).count();
    said.push(format!(
        "Wrote {shown}: {} ({required} in every build, {} not), read from {}.",
        crate::plural(keys.len(), "key"),
        keys.len() - required,
        labels.join(", ")
    ));
    if let Some(line) = add_dependency(&project.root, name)? {
        said.push(line);
    }
    said.extend(undeclared_flavor_files(project));
    said.extend(crate::env::ensure_ignored(&project.root)?);
    said.push(format!(
        "Read them with {lib}::get().{} or {lib}::value({lib}::Key::{}). The crate holds no \
         value: commit it.",
        keys[0].field, keys[0].variant
    ));
    Ok(said)
}

/// Adds `name = { path = "packages/<name>" }` to the application's `[dependencies]`, unless it
/// is there; what was done, for a person.
fn add_dependency(root: &Path, name: &str) -> Result<Option<String>, String> {
    let path = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Cargo.toml: {e}"))?;
    let line = format!("{name} = {{ path = \"{PACKAGES}/{name}\" }}");
    match with_dependency(&text, name, &line) {
        None => Ok(None),
        Some(text) => {
            std::fs::write(&path, text).map_err(|e| format!("Cargo.toml: {e}"))?;
            Ok(Some(format!(
                "Cargo.toml: added `{line}` to [dependencies]."
            )))
        }
    }
}

/// The manifest with `line` at the end of its `[dependencies]` (a new one at the end when it
/// has none); `None` when `name` is a dependency already.
pub(crate) fn with_dependency(manifest: &str, name: &str, line: &str) -> Option<String> {
    let newline = if manifest.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines: Vec<&str> = manifest.lines().collect();
    let mut section = String::new();
    let mut end_of_dependencies = None;
    for (i, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with('[') {
            section = trimmed
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if section == format!("dependencies.{name}") {
                return None;
            }
            continue;
        }
        if section == "dependencies" {
            let key = trimmed.split(['=', '.']).next().unwrap_or("").trim();
            if key == name || key == format!("\"{name}\"") {
                return None;
            }
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                end_of_dependencies = Some(i);
            }
        }
    }
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match end_of_dependencies {
        Some(i) => out.insert(i + 1, line.to_string()),
        None => {
            // An empty `[dependencies]`, or none.
            match lines.iter().position(|l| l.trim() == "[dependencies]") {
                Some(i) => out.insert(i + 1, line.to_string()),
                None => {
                    if out.last().is_some_and(|l| !l.trim().is_empty()) {
                        out.push(String::new());
                    }
                    out.push("[dependencies]".to_string());
                    out.push(line.to_string());
                }
            }
        }
    }
    let mut text = out.join(newline);
    text.push_str(newline);
    Some(text)
}

/// A line for each `.env.<name>` file no build reads, its flavor undeclared.
fn undeclared_flavor_files(project: &Project) -> Vec<String> {
    let declared: Vec<&str> = project
        .flavors
        .iter()
        .flat_map(|f| crate::variant::flavor_spellings(&f.name))
        .collect();
    let mut said = Vec::new();
    let mut names = crate::env::plain_env_files(&project.root);
    names.extend(crate::env::encrypted_env_files(&project.root));
    for name in names {
        let plain = name
            .strip_suffix(crate::env_crypto::SUFFIX)
            .unwrap_or(&name);
        let Some(flavor) = plain.strip_prefix(".env.") else {
            continue;
        };
        if !declared.contains(&flavor) {
            said.push(format!(
                "{name} is read by no build: Cargo.toml declares no flavor `{flavor}` \
                 ([package.metadata.frus.flavors.{flavor}])."
            ));
        }
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_for_the_code() {
        for (key, field, variant) in [
            ("API_URL", "api_url", "ApiUrl"),
            ("apiUrl", "api_url", "ApiUrl"),
            ("ApiURL", "api_url", "ApiUrl"),
            ("HTTPServer", "http_server", "HttpServer"),
            ("OAUTH2_CLIENT_ID", "oauth2_client_id", "Oauth2ClientId"),
            ("__private", "private", "Private"),
            ("TYPE", "type_value", "Type"),
            ("self", "self_value", "SelfValue"),
            ("_1ST", "key_1_st", "Key1St"),
            ("base64Url", "base64_url", "Base64Url"),
        ] {
            assert_eq!(field_name(key).as_deref(), Some(field), "{key}");
            assert_eq!(variant_name(key).as_deref(), Some(variant), "{key}");
        }
        assert_eq!(field_name("__"), None);
    }

    fn builds(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        list.iter()
            .map(|(label, keys)| {
                (
                    label.to_string(),
                    keys.iter().map(|k| k.to_string()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn a_key_some_build_lacks_is_optional() {
        let keys = keys(&builds(&[
            ("dev", &["API_URL", "DEBUG"]),
            ("prod", &["API_URL", "SENTRY_DSN"]),
        ]))
        .unwrap();
        let names: Vec<_> = keys.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["API_URL", "DEBUG", "SENTRY_DSN"]);
        assert!(keys[0].required());
        assert_eq!(keys[1].missing_from, ["prod"]);
        assert_eq!(keys[2].missing_from, ["dev"]);

        let error = keys_error(&[("dev", &["apiUrl", "API_URL"])]);
        assert!(error.contains("both read as `api_url`"), "{error}");
        let error = keys_error(&[("dev", &["apiurl", "APIURL"])]);
        assert!(error.contains("differ only in capitals"), "{error}");
        let error = keys_error(&[("dev", &["__"])]);
        assert!(error.contains("no letter or digit"), "{error}");
    }

    fn keys_error(list: &[(&str, &[&str])]) -> String {
        keys(&builds(list)).unwrap_err()
    }

    #[test]
    fn the_crate_reads_every_key() {
        let keys = keys(&builds(&[
            ("dev", &["API_URL", "apiKey"]),
            ("prod", &["API_URL"]),
        ]))
        .unwrap();
        let text = lib_text("my-app", "env", &keys, &["dev".into(), "prod".into()]);
        assert!(text.contains("#[frus::env(obfuscate)]\npub struct Env {"));
        assert!(text.contains("    #[key(\"API_URL\")]\n    pub api_url: &'static str,\n"));
        assert!(text.contains(
            "    /// `apiKey`: `None` in the build of prod, which does not give it.\n    \
             #[key(\"apiKey\")]\n    pub api_key: Option<&'static str>,\n"
        ));
        assert!(text.contains("            Key::ApiUrl => Some(self.api_url),\n"));
        assert!(text.contains("            Key::ApiKey => self.api_key,\n"));
        assert!(text.contains("pub const ALL: [Key; 2] = [\n"));
        assert!(text.contains("            Key::ApiKey => \"apiKey\",\n"));
        assert!(text.contains("//! let url: &str = env::get().api_url;\n"));
        // `frus env` reads the struct back as the macro does.
        let read = crate::env::structs_in(&text);
        assert_eq!(read.len(), 1);
        let fields: Vec<_> = read[0]
            .1
            .iter()
            .map(|f| (f.key.as_str(), f.optional))
            .collect();
        assert_eq!(fields, [("API_URL", false), ("apiKey", true)]);
    }

    #[test]
    fn the_crate_depends_on_frus_as_the_application_does() {
        let cases = [
            (
                "[dependencies]\nfrus = \"0.8\"\n",
                Some("frus = { version = \"0.8\", default-features = false }"),
            ),
            (
                "[dependencies]\nfrus = { path = \"../../crates/frus\", features = [\"net\", \
                 \"json\"] }\n",
                Some("frus = { path = \"../../../../crates/frus\", default-features = false }"),
            ),
            (
                "[dependencies]\nfrus = { git = \"https://example.com/frus\", branch = \"main\" \
                 } # pinned\n",
                Some(
                    "frus = { git = \"https://example.com/frus\", branch = \"main\", \
                     default-features = false }",
                ),
            ),
            (
                "[dependencies]\nfrus = { path = \"D:\\\\src\\\\frus\\\\crates\\\\frus\" }\n",
                Some("frus = { path = \"D:\\\\src\\\\frus\\\\crates\\\\frus\", default-features = false }"),
            ),
            (
                "[dependencies]\nfrus = { path = 'C:\\frus\\crates\\frus' }\n",
                Some("frus = { path = \"C:\\\\frus\\\\crates\\\\frus\", default-features = false }"),
            ),
            (
                "[dependencies]\nfrus.workspace = true\n",
                Some("frus = { workspace = true }"),
            ),
            (
                "[dependencies.frus]\nversion = \"0.8.1\"\nfeatures = [\"net\"]\n",
                Some("frus = { version = \"0.8.1\", default-features = false }"),
            ),
            (
                "[dev-dependencies]\nfrus = \"0.8\"\n[dependencies]\nfrust = \"1\"\n",
                None,
            ),
        ];
        for (manifest, expected) in cases {
            assert_eq!(frus_dependency(manifest).as_deref(), expected, "{manifest}");
        }
    }

    #[test]
    fn absolute_paths_are_told_on_every_system() {
        for path in [
            "/opt/frus",
            "D:\\src\\frus",
            "d:/src/frus",
            "\\\\host\\frus",
        ] {
            assert!(is_absolute(path), "{path}");
        }
        for path in ["../frus", "..\\frus", "crates/frus", "D:frus", ""] {
            assert!(!is_absolute(path), "{path}");
        }
    }

    #[test]
    fn the_application_gets_the_crate_once() {
        let manifest = "[package]\nname = \"app\"\n\n[dependencies]\nfrus = \"0.8\"\n\n\
                        [package.metadata.android]\npackage = \"a.b\"\n";
        let line = "env = { path = \"packages/env\" }";
        let with = with_dependency(manifest, "env", line).unwrap();
        assert_eq!(
            with,
            "[package]\nname = \"app\"\n\n[dependencies]\nfrus = \"0.8\"\n\
             env = { path = \"packages/env\" }\n\n[package.metadata.android]\npackage = \
             \"a.b\"\n"
        );
        assert_eq!(with_dependency(&with, "env", line), None);
        assert_eq!(
            with_dependency(
                "[package]\nname = \"app\"\n[dependencies.env]\npath = \"x\"\n",
                "env",
                line
            ),
            None
        );
        let bare = with_dependency("[package]\nname = \"app\"\n", "env", line).unwrap();
        assert_eq!(
            bare,
            "[package]\nname = \"app\"\n\n[dependencies]\nenv = { path = \"packages/env\" }\n"
        );
        let crlf = with_dependency("[package]\r\n[dependencies]\r\n", "env", line).unwrap();
        assert_eq!(
            crlf,
            "[package]\r\n[dependencies]\r\nenv = { path = \"packages/env\" }\r\n"
        );
    }

    #[test]
    fn crate_names_are_checked() {
        assert!(check_package_name("env").is_ok());
        assert!(check_package_name("app-env").is_ok());
        assert!(check_package_name("app_env2").is_ok());
        for bad in [
            "", "1env", "-env", "env/x", "a b", "type", "std", "frus", "self",
        ] {
            assert!(check_package_name(bad).is_err(), "{bad}");
        }
    }
}
