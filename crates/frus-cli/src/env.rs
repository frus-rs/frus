// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus env` (milestone 966): the keys the application's `#[frus::env]` structs read, as the
//! build will give them.
//!
//! - `frus env init` writes `.env.example`, every key with no value, and keeps the `.env` files
//!   out of version control (`.gitignore`).
//! - `frus env check` says, for every flavor (or the one named), which required key no source
//!   gives and which value the build would refuse, so a release machine missing a production key
//!   fails in CI, not halfway through a build.
//!
//! The structs are found in the sources, not compiled: `src/**/*.rs` is read for
//! `#[frus::env]` (or `#[env]`), and each field's key, type, `#[default]` and `Option` taken as
//! the macro takes them. A struct with a `prefix` of its own reads other variables than the
//! defines, and is left out.

use std::path::{Path, PathBuf};

use crate::cargo::Mode;
use crate::project::Project;
use crate::variant::Variant;

/// The prefix of the defines, which a struct without `prefix = "…"` reads.
const DEFINE_PREFIX: &str = "FRUS_DEFINE_";

/// One `#[frus::env]` struct, as the sources declare it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvStruct {
    pub name: String,
    /// The file, relative to the application's root, `/`-separated.
    pub file: String,
    pub fields: Vec<EnvField>,
}

/// One of its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvField {
    pub key: String,
    /// The type as written, `Option<…>` taken off.
    pub ty: String,
    /// Whether the field is an `Option`.
    pub optional: bool,
    /// Whether it has a `#[default("…")]`.
    pub has_default: bool,
}

impl EnvField {
    /// Whether the build stops when no source gives it.
    pub(crate) fn required(&self) -> bool {
        !self.optional && !self.has_default
    }
}

/// What `frus env` was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Init,
    Check(Variant),
}

pub(crate) fn command(action: Action) -> Result<std::process::ExitCode, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let project = Project::find(&here)?;
    let structs = scan(&project.root)?;
    match action {
        Action::Init => {
            let said = init(&project.root, &structs)?;
            for line in said {
                println!("{line}");
            }
            Ok(std::process::ExitCode::SUCCESS)
        }
        Action::Check(variant) => {
            let report = check(&project, &here, &structs, &variant)?;
            print!("{}", report.text);
            if report.ok {
                Ok(std::process::ExitCode::SUCCESS)
            } else {
                Err(report.summary)
            }
        }
    }
}

// --- Reading the sources -----------------------------------------------------------------

/// Every `#[frus::env]` struct under `root/src`, in file order.
pub(crate) fn scan(root: &Path) -> Result<Vec<EnvStruct>, String> {
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.sort();
    let mut structs = Vec::new();
    for path in files {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (name, fields) in structs_in(&text) {
            structs.push(EnvStruct {
                name,
                file: file.clone(),
                fields,
            });
        }
    }
    Ok(structs)
}

fn rust_files(dir: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

/// The text with its comments blanked out, strings and characters kept as they are, so that
/// a `//` in a URL stays and a commented-out struct is not read.
fn without_comments(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            out.push(' ');
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            out.push(' ');
        } else if c == 'r'
            && matches!(next, Some('"' | '#'))
            && (i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '_'))
        {
            // A raw string: r"…", r#"…"#.
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            j += 1;
            loop {
                if j >= chars.len() {
                    break;
                }
                if chars[j] == '"' && (0..hashes).all(|h| chars.get(j + 1 + h) == Some(&'#')) {
                    j += 1 + hashes;
                    break;
                }
                j += 1;
            }
            // Its text is nothing a struct is read from: blanked, so that an attribute
            // written inside one is not taken for code.
            out.push_str("\"\"");
            i = j;
        } else if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
        } else if c == '\'' && (next == Some('\\') || chars.get(i + 2) == Some(&'\'')) {
            // A character, `'"'` among them; a lifetime has no closing quote.
            let start = i;
            i += 1;
            if chars.get(i) == Some(&'\\') {
                i += 1;
            }
            while i < chars.len() && chars[i] != '\'' {
                i += 1;
            }
            i = (i + 1).min(chars.len());
            out.extend(&chars[start..i]);
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The `#[frus::env]` structs of one file's text: their names and fields.
fn structs_in(text: &str) -> Vec<(String, Vec<EnvField>)> {
    let text = without_comments(text);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = next_env_attribute(&text, from) {
        let (args, after) = attribute_body(&text, at);
        from = after;
        if prefix_of(args) != DEFINE_PREFIX {
            continue;
        }
        let rest = &text[after..];
        let Some(struct_at) = find_word(rest, "struct") else {
            break;
        };
        // Only other attributes and the visibility come between: `#[frus::env]` on something
        // else, or on nothing, is the macro's error to make.
        let between = &rest[..struct_at];
        if between.contains(';') || between.contains('{') {
            continue;
        }
        let rest = &rest[struct_at + "struct".len()..];
        let name: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let Some(open) = rest.find('{') else {
            break;
        };
        let Some(close) = matching(rest, open) else {
            break;
        };
        found.push((name, fields_in(&rest[open + 1..close])));
        from = after + struct_at;
    }
    found
}

/// Where the next `#[frus::env]` or `#[env]` attribute starts, at its `#`.
fn next_env_attribute(text: &str, from: usize) -> Option<usize> {
    let mut at = from;
    while let Some(found) = text[at..].find("#[") {
        let start = at + found;
        let inner = text[start + 2..].trim_start();
        let inner = inner.strip_prefix("::").unwrap_or(inner);
        let inner = inner.strip_prefix("frus::").unwrap_or(inner);
        if let Some(rest) = inner.strip_prefix("env") {
            if rest.trim_start().starts_with([']', '(']) {
                return Some(start);
            }
        }
        at = start + 2;
    }
    None
}

/// The arguments of the attribute at `at` (between its parentheses, if any) and where it ends.
fn attribute_body(text: &str, at: usize) -> (&str, usize) {
    let open = at + 1;
    let close = matching(text, open).unwrap_or(text.len().saturating_sub(1));
    let body = &text[open + 1..close];
    let args = match (body.find('('), body.rfind(')')) {
        (Some(a), Some(b)) if a < b => &body[a + 1..b],
        _ => "",
    };
    (args, close + 1)
}

/// The prefix an attribute's arguments give: `prefix = "…"`.
fn prefix_of(args: &str) -> String {
    let Some(at) = find_word(args, "prefix") else {
        return DEFINE_PREFIX.to_string();
    };
    let rest = args[at + "prefix".len()..].trim_start();
    rest.strip_prefix('=')
        .and_then(|r| first_string(r.trim_start()))
        .unwrap_or_else(|| DEFINE_PREFIX.to_string())
}

/// The first string literal at the start of `text`, unescaped as far as a key needs.
fn first_string(text: &str) -> Option<String> {
    let text = text.strip_prefix('"')?;
    let end = text.find('"')?;
    Some(text[..end].to_string())
}

/// Where `word` starts in `text` as a word of its own.
fn find_word(text: &str, word: &str) -> Option<usize> {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut at = 0;
    while let Some(found) = text[at..].find(word) {
        let start = at + found;
        let end = start + word.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(is_ident) && !after.is_some_and(is_ident) {
            return Some(start);
        }
        at = end;
    }
    None
}

/// The index of the bracket closing the one at `open` (`(`, `[`, `{` or `<`), strings skipped.
fn matching(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The fields of a struct's body: split at the commas outside brackets.
fn fields_in(body: &str) -> Vec<EnvField> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts.into_iter().filter_map(field_in).collect()
}

/// One field: its attributes, then `pub name: Type`.
fn field_in(text: &str) -> Option<EnvField> {
    let mut rest = text.trim();
    if rest.is_empty() {
        return None;
    }
    let mut key = None;
    let mut has_default = false;
    while rest.starts_with('#') {
        let open = rest.find('[')?;
        let close = matching(rest, open)?;
        let inner = rest[open + 1..close].trim();
        if let Some(args) = inner.strip_prefix("key") {
            key = first_string(args.trim_start().strip_prefix('(')?.trim_start());
        } else if inner.starts_with("default") {
            has_default = true;
        }
        rest = rest[close + 1..].trim_start();
    }
    let (name, ty) = rest.split_once(':')?;
    let name = name
        .split_whitespace()
        .last()?
        .trim_start_matches("r#")
        .to_string();
    let ty: String = ty.split_whitespace().collect::<Vec<_>>().join(" ");
    let (ty, optional) = match option_inner(&ty) {
        Some(inner) => (inner.to_string(), true),
        None => (ty, false),
    };
    Some(EnvField {
        key: key.unwrap_or_else(|| name.to_uppercase()),
        ty,
        optional,
        has_default,
    })
}

/// `T` of `Option<T>` (`std::option::Option<T>` too).
fn option_inner(ty: &str) -> Option<&str> {
    let at = ty.find("Option")?;
    let path = &ty[..at];
    if !path.trim().is_empty() && !path.trim_end().ends_with("::") {
        return None;
    }
    let rest = ty[at + "Option".len()..].trim();
    rest.strip_prefix('<')?.strip_suffix('>').map(str::trim)
}

// --- What a value must be ----------------------------------------------------------------

/// Why the build would refuse `value` for a field of type `ty`: the macro's own rules.
fn refusal(ty: &str, value: &str) -> Option<String> {
    let (min, max): (i128, i128) = match ty {
        "bool" => {
            return (!matches!(value, "true" | "false" | "1" | "0"))
                .then(|| "`true`, `false`, `1` or `0`".to_string());
        }
        "f32" | "f64" => return (!is_float(value)).then(|| format!("a number (`{ty}`)")),
        "u8" => (0, u8::MAX.into()),
        "u16" => (0, u16::MAX.into()),
        "u32" => (0, u32::MAX.into()),
        "u64" | "usize" => (0, u64::MAX.into()),
        "i8" => (i8::MIN.into(), i8::MAX.into()),
        "i16" => (i16::MIN.into(), i16::MAX.into()),
        "i32" => (i32::MIN.into(), i32::MAX.into()),
        "i64" | "isize" => (i64::MIN.into(), i64::MAX.into()),
        _ => return None,
    };
    let digits = value.strip_prefix('-').unwrap_or(value);
    let fits = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && value
            .parse::<i128>()
            .is_ok_and(|n| (min..=max).contains(&n));
    (!fits).then(|| format!("a whole number that fits a `{ty}`"))
}

/// The float grammar the macro accepts: a sign, digits with an optional point, an exponent.
fn is_float(value: &str) -> bool {
    let s = value.strip_prefix(['-', '+']).unwrap_or(value);
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(at) => (&s[..at], Some(&s[at + 1..])),
        None => (s, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = digits(whole) && digits(fraction) && whole.len() + fraction.len() > 0;
    let exponent_ok = exponent.is_none_or(|e| {
        let e = e.strip_prefix(['-', '+']).unwrap_or(e);
        !e.is_empty() && digits(e)
    });
    mantissa_ok && exponent_ok
}

// --- frus env init -----------------------------------------------------------------------

/// The lines `.gitignore` gets: every `.env` file but the example.
const IGNORED: [&str; 3] = [".env", ".env.*", "!.env.example"];

/// Writes `.env.example` and completes `.gitignore`; what was done, said for a person.
pub(crate) fn init(root: &Path, structs: &[EnvStruct]) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    let example = root.join(".env.example");
    let had = example.is_file();
    std::fs::write(&example, example_text(structs))
        .map_err(|e| format!("{}: {e}", example.display()))?;
    let keys: usize = structs.iter().map(|s| s.fields.len()).sum();
    said.push(format!(
        "{} .env.example: {}.",
        if had { "Rewrote" } else { "Wrote" },
        match keys {
            0 => "no #[frus::env] struct found in src/, so no key yet".to_string(),
            1 => "1 key".to_string(),
            n => format!("{n} keys"),
        }
    ));
    let gitignore = root.join(".gitignore");
    let text = std::fs::read_to_string(&gitignore).unwrap_or_default();
    let added = ignore_lines(&text);
    if !added.is_empty() {
        let mut text = text;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(
            "# Values for the build stay out of the repository; .env.example lists the keys.\n",
        );
        for line in &added {
            text.push_str(line);
            text.push('\n');
        }
        std::fs::write(&gitignore, text).map_err(|e| format!("{}: {e}", gitignore.display()))?;
        said.push(format!(".gitignore: added {}.", added.join(", ")));
    }
    Ok(said)
}

/// The lines of [`IGNORED`] a `.gitignore` lacks.
pub(crate) fn ignore_lines(gitignore: &str) -> Vec<&'static str> {
    let has: Vec<&str> = gitignore.lines().map(str::trim).collect();
    IGNORED
        .iter()
        .copied()
        .filter(|line| !has.contains(line))
        .collect()
}

/// `.env.example`: every key, with no value, the struct and the field's type in a comment.
pub(crate) fn example_text(structs: &[EnvStruct]) -> String {
    let mut text = String::from(
        "# The keys of the application's #[frus::env] structs, written by `frus env init`.\n\
         # Copy this file to .env (every build) or .env.<flavor> (one flavor) and fill it in;\n\
         # those files stay out of the repository. A key left commented out takes its default.\n",
    );
    for s in structs {
        text.push_str(&format!("\n# {} ({})\n", s.name, s.file));
        for field in &s.fields {
            let note = if field.optional {
                ", optional"
            } else if field.has_default {
                ", has a default"
            } else {
                ""
            };
            // A key the build can do without is commented out: copied as it is, an empty value
            // would be given, and refused for a number or a boolean.
            let off = if field.required() { "" } else { "# " };
            text.push_str(&format!("# {}{note}\n{off}{}=\n", field.ty, field.key));
        }
    }
    text
}

// --- frus env check ----------------------------------------------------------------------

/// What `frus env check` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub ok: bool,
    /// For a person, one line per build checked and one per problem.
    pub text: String,
    /// The error the command ends with when not `ok`.
    pub summary: String,
}

/// Checks the builds `variant` names (its flavor; every declared flavor when it names none; the
/// plain build when the application declares none) against the structs' keys.
pub(crate) fn check(
    project: &Project,
    here: &Path,
    structs: &[EnvStruct],
    variant: &Variant,
) -> Result<Report, String> {
    let flavors: Vec<Option<String>> = match &variant.flavor {
        Some(name) => vec![Some(name.clone())],
        None if project.flavors.is_empty() => vec![None],
        None => project
            .flavors
            .iter()
            .map(|f| Some(f.name.clone()))
            .collect(),
    };
    let fields: Vec<&EnvField> = structs.iter().flat_map(|s| &s.fields).collect();
    let mut text = String::new();
    let mut problems = 0;
    if fields.is_empty() {
        text.push_str("No #[frus::env] struct in src/: nothing to check.\n");
    }
    for flavor in &flavors {
        let mut project = project.clone();
        let one = Variant {
            flavor: flavor.clone(),
            ..variant.clone()
        };
        one.apply(Mode::Release, &mut project, here)?;
        let given = &project.variant.defines;
        let label = match flavor {
            Some(name) => format!("flavor {name}"),
            None => "the build without a flavor".to_string(),
        };
        let mut lines = Vec::new();
        for field in &fields {
            match given.iter().rev().find(|(k, _)| *k == field.key) {
                None if field.required() => lines.push(format!(
                    "  {} is not given ({}, no default)",
                    field.key, field.ty
                )),
                None => {}
                Some((_, value)) => {
                    if let Some(wants) = refusal(&field.ty, value) {
                        lines.push(format!("  {} is `{value}`, not {wants}", field.key));
                    }
                }
            }
        }
        let from = if project.variant.env_files.is_empty() {
            String::new()
        } else {
            format!(" (from {})", project.variant.env_files.join(", "))
        };
        if lines.is_empty() {
            text.push_str(&format!("ok    {label}{from}\n"));
        } else {
            problems += lines.len();
            text.push_str(&format!("FAIL  {label}{from}\n"));
            for line in lines {
                text.push_str(&line);
                text.push('\n');
            }
        }
    }
    let summary = format!(
        "{} the build would stop on: give the keys in .env, .env.<flavor>, a flavor's defines, \
         or with --define / --define-from-file",
        crate::plural(problems, "key")
    );
    Ok(Report {
        ok: problems == 0,
        text,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r##"
use frus::prelude::*;

/// Where the application talks to. // not a comment's end
#[frus::env]
#[derive(Debug)]
pub struct Env {
    /// The server, `https://…`.
    pub api_url: &'static str,
    pub retries: u16, // RETRIES
    #[default("false")]
    pub debug: bool,
    #[key("SENTRY")]
    pub sentry_dsn: Option<&'static str>,
    pub ratio: std::option::Option<f64>,
    #[default("https://example.com/a,b")]
    pub r#home: String,
}

// #[frus::env]
// pub struct Commented { pub nope: u8 }

/* #[frus::env] pub struct Blocked { pub nope: u8 } */

#[frus::env(prefix = "CARGO_PKG_")]
struct Package {
    name: &'static str,
}

#[env]
struct Short {
    pub map: Option<Vec<(u8, u16)>>,
    #[default("x")]
    pub quote: char,
}

fn quote() -> char { '"' }
const RAW: &str = r#"#[frus::env] struct InRaw { x: u8 }"#;
"##;

    #[test]
    fn structs_are_read_as_the_macro_reads_them() {
        let found = structs_in(SOURCE);
        let names: Vec<_> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["Env", "Short"],
            "commented, raw and prefixed ones are skipped"
        );
        let env = &found[0].1;
        let keys: Vec<_> = env.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            ["API_URL", "RETRIES", "DEBUG", "SENTRY", "RATIO", "HOME"]
        );
        let required: Vec<_> = env
            .iter()
            .filter(|f| f.required())
            .map(|f| &f.key)
            .collect();
        assert_eq!(required, ["API_URL", "RETRIES"]);
        assert_eq!(env[0].ty, "&'static str");
        assert_eq!(env[3].ty, "&'static str");
        assert!(env[3].optional);
        assert_eq!(env[4].ty, "f64");
        assert!(env[4].optional);
        assert!(env[5].has_default);
        let short = &found[1].1;
        assert_eq!(short[0].ty, "Vec<(u8, u16)>");
        assert_eq!(short.len(), 2);
    }

    #[test]
    fn values_are_judged_as_the_macro_judges_them() {
        assert_eq!(refusal("bool", "true"), None);
        assert_eq!(refusal("bool", "0"), None);
        assert!(refusal("bool", "yes").is_some());
        assert_eq!(refusal("u8", "255"), None);
        assert!(refusal("u8", "256").is_some());
        assert!(refusal("u8", "-1").is_some());
        assert!(refusal("u16", "+5").is_some(), "no plus sign");
        assert!(refusal("u16", "").is_some());
        assert_eq!(refusal("i8", "-128"), None);
        assert_eq!(refusal("u64", "18446744073709551615"), None);
        assert!(refusal("i64", "9223372036854775808").is_some());
        assert_eq!(refusal("f64", "-1.5e3"), None);
        assert_eq!(refusal("f32", ".5"), None);
        assert!(refusal("f64", "inf").is_some());
        assert!(refusal("f64", "1e").is_some());
        assert!(refusal("f64", ".").is_some());
        assert_eq!(refusal("&'static str", "anything"), None);
        assert_eq!(refusal("String", ""), None);
    }

    fn app(name: &str, manifest_extra: &str) -> (PathBuf, Project) {
        let dir = std::env::temp_dir().join(format!("frus-env-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/config")).unwrap();
        std::fs::write(dir.join("src/config/env.rs"), SOURCE).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "mod config;\n").unwrap();
        let manifest = format!(
            "[package]\nname = \"app\"\nversion = \"1.0.0\"\n\n[package.metadata.android]\n\
             package = \"com.acme.app\"\n{manifest_extra}"
        );
        let project = Project::from_manifest(&dir, &manifest).unwrap();
        (dir, project)
    }

    #[test]
    fn init_writes_the_keys_and_keeps_the_values_out_of_git() {
        let (dir, _) = app("init", "");
        std::fs::write(dir.join(".gitignore"), "/target\n.env").unwrap();
        let structs = scan(&dir).unwrap();
        assert_eq!(structs[0].file, "src/config/env.rs");
        let said = init(&dir, &structs).unwrap();
        assert_eq!(said[0], "Wrote .env.example: 8 keys.");
        assert_eq!(said[1], ".gitignore: added .env.*, !.env.example.");
        let example = std::fs::read_to_string(dir.join(".env.example")).unwrap();
        assert!(example.contains("\n# Env (src/config/env.rs)\n# &'static str\nAPI_URL=\n"));
        assert!(example.contains("# bool, has a default\n# DEBUG=\n"));
        assert!(example.contains("# &'static str, optional\n# SENTRY=\n"));
        // Copied as it is, the example gives nothing the build would refuse.
        let given = crate::variant::defines_from_env(&example).unwrap();
        let keys: Vec<_> = given.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["API_URL", "RETRIES"]);
        assert!(
            example
                .lines()
                .all(|l| l.starts_with('#') || l.is_empty() || l.ends_with('=')),
            "no values: {example}"
        );
        let gitignore = std::fs::read_to_string(dir.join(".gitignore")).unwrap();
        assert!(gitignore.starts_with("/target\n.env\n# Values"));
        assert!(gitignore.ends_with(".env.*\n!.env.example\n"));

        // Again: the example is rewritten, the .gitignore left as it is.
        let said = init(&dir, &structs).unwrap();
        assert_eq!(said, ["Rewrote .env.example: 8 keys."]);
        assert_eq!(
            std::fs::read_to_string(dir.join(".gitignore")).unwrap(),
            gitignore
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn check_names_each_flavor_s_missing_and_unreadable_keys() {
        let (dir, project) = app(
            "check",
            "\n[package.metadata.frus.flavors.dev]\n\n[package.metadata.frus.flavors.prod]\n\n\
             [package.metadata.frus.flavors.prod.defines]\nRETRIES = 3\n",
        );
        std::fs::write(dir.join(".env"), "API_URL=https://shared\n").unwrap();
        std::fs::write(dir.join(".env.development"), "RETRIES=lots\n").unwrap();
        let structs = scan(&dir).unwrap();
        let report = check(&project, &dir, &structs, &Variant::default()).unwrap();
        assert!(!report.ok);
        assert_eq!(
            report.text,
            "FAIL  flavor dev (from .env, .env.development)\n  \
             RETRIES is `lots`, not a whole number that fits a `u16`\n\
             ok    flavor prod (from .env)\n"
        );
        assert!(report.summary.starts_with("1 key the build would stop on"));

        // One flavor, and what the line adds, as the build takes it.
        let variant = Variant {
            flavor: Some("dev".into()),
            defines: vec![crate::variant::Define::Value("RETRIES".into(), "5".into())],
            ..Variant::default()
        };
        let report = check(&project, &dir, &structs, &variant).unwrap();
        assert!(report.ok, "{}", report.text);
        assert_eq!(
            report.text,
            "ok    flavor dev (from .env, .env.development)\n"
        );

        // No flavor declared: the plain build, and a key no source gives.
        let (bare, project) = app("check-bare", "");
        let report = check(&project, &bare, &scan(&bare).unwrap(), &Variant::default()).unwrap();
        assert_eq!(
            report.text,
            "FAIL  the build without a flavor\n  API_URL is not given (&'static str, no default)\n  \
             RETRIES is not given (u16, no default)\n"
        );
        assert!(report.summary.starts_with("2 keys"));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&bare).unwrap();
    }
}
