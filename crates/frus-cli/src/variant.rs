// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What `frus run` and `frus build` build besides the platform (milestone 790): the mode
//! (`--debug`, `--profile`, `--release`), the flavor (`--flavor`), the values given to the code
//! (`--define`, `--define-from-file`) and the version (`--build-name`, `--build-number`).
//!
//! They reach the code as environment variables of the build (`FRUS_BUILD_MODE`, `FRUS_FLAVOR`,
//! `FRUS_DEFINE_<KEY>`, `FRUS_BUILD_NAME`, `FRUS_BUILD_NUMBER`), which the shell reads at compile
//! time: cargo, cargo-apk and the web build inherit them from this process, and cargo builds
//! again when one changes. The packages carry the rest: Android's application id, label,
//! version name and code, and the installers' names and versions.
//!
//! A flavor is declared once, in the application's `Cargo.toml`:
//!
//! ```toml
//! [package.metadata.frus.flavors.dev]
//! app_name = "My App Dev"            # the name people see
//! application_id_suffix = ".dev"     # installs beside the other flavors on Android
//! resources = "flavors/dev/res"      # Android resources laid over res/ (the icon)
//! features = ["dev"]                 # cargo features it turns on
//!
//! [package.metadata.frus.flavors.dev.defines]
//! API_URL = "https://dev.example.com"
//! ```
//!
//! Beside the manifest, a `.env` file gives every build its defines, and `.env.<flavor>` those
//! of one flavor (milestone 965). They sit between the flavor's table and the command line: the
//! table, then `.env`, then `.env.<flavor>`, then `--define-from-file`, then `--define`.

use std::path::{Path, PathBuf};

use crate::cargo::Mode;
use crate::project::{string_list, string_value, Project};

/// A flavor, as the manifest declares it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Flavor {
    pub name: String,
    /// `app_name`: the label on Android, the installers' name.
    pub app_name: Option<String>,
    /// `application_id_suffix`: added to Android's application id.
    pub id_suffix: Option<String>,
    /// `resources`: a directory of Android resources laid over the application's.
    pub resources: Option<String>,
    /// `features`: the cargo features it turns on. None: the feature named like the flavor,
    /// when the package has one.
    pub features: Option<Vec<String>>,
    /// `[…flavors.<name>.defines]`.
    pub defines: Vec<(String, String)>,
}

impl Flavor {
    pub(crate) fn named(name: &str) -> Flavor {
        Flavor {
            name: name.to_string(),
            ..Flavor::default()
        }
    }

    /// One `key = value` line of the flavor's table, or of its `defines`.
    pub(crate) fn read(&mut self, defines: bool, key: &str, raw: &str) {
        if defines {
            if let Some(value) = scalar(raw) {
                self.defines
                    .push((key.trim_matches('"').to_string(), value));
            }
            return;
        }
        match key {
            "app_name" => self.app_name = string_value(raw),
            "application_id_suffix" => self.id_suffix = string_value(raw),
            "resources" => self.resources = string_value(raw),
            "features" => self.features = Some(string_list(raw)),
            _ => {}
        }
    }
}

/// A TOML value a define can take: a string, a number, a boolean.
fn scalar(raw: &str) -> Option<String> {
    string_value(raw).or_else(|| {
        let bare = raw.split('#').next()?.trim();
        (!bare.is_empty() && !bare.starts_with(['[', '{'])).then(|| bare.to_string())
    })
}

/// The flags, as given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Variant {
    pub flavor: Option<String>,
    /// `--define` and `--define-from-file`, in the order given: a later one wins.
    pub defines: Vec<Define>,
    pub build_name: Option<String>,
    pub build_number: Option<u32>,
}

/// One `--define` or `--define-from-file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Define {
    Value(String, String),
    File(PathBuf),
}

/// Reads one of the flags `frus run` and `frus build` share. `Ok(false)`: not one of them.
/// `value` takes the flag's value (`--flag value` or `--flag=value`).
pub(crate) fn parse_flag(
    flag: &str,
    has_inline_value: bool,
    value: &mut dyn FnMut(&str) -> Result<String, String>,
    variant: &mut Variant,
    mode: &mut Option<Mode>,
) -> Result<bool, String> {
    let set_mode = |mode: &mut Option<Mode>, new: Mode| match mode {
        Some(old) if *old != new => Err(format!(
            "--{} and --{}: one mode at a time",
            old.name(),
            new.name()
        )),
        _ => {
            *mode = Some(new);
            Ok(true)
        }
    };
    match flag {
        "--debug" if !has_inline_value => set_mode(mode, Mode::Debug),
        "--profile" if !has_inline_value => set_mode(mode, Mode::Profile),
        "--release" if !has_inline_value => set_mode(mode, Mode::Release),
        "--flavor" => {
            let name = value(flag)?;
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(format!(
                    "--flavor takes a name of letters, digits, `_` and `-`, not `{name}`"
                ));
            }
            crate::set_once(&mut variant.flavor, name, "--flavor")?;
            Ok(true)
        }
        "--define" | "--dart-define" => {
            let text = value("--define")?;
            let (key, val) = text
                .split_once('=')
                .ok_or_else(|| format!("--define takes KEY=VALUE, not `{text}`"))?;
            check_key(key)?;
            variant
                .defines
                .push(Define::Value(key.to_string(), val.to_string()));
            Ok(true)
        }
        "--define-from-file" => {
            let path = value(flag)?;
            variant.defines.push(Define::File(PathBuf::from(path)));
            Ok(true)
        }
        "--build-name" => {
            let name = value(flag)?;
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(format!(
                    "--build-name takes a version such as 1.2.3, not `{name}`"
                ));
            }
            crate::set_once(&mut variant.build_name, name, "--build-name")?;
            Ok(true)
        }
        "--build-number" => {
            let text = value(flag)?;
            let number: u32 = text
                .parse()
                .ok()
                .filter(|n| (1..=2_100_000_000).contains(n))
                .ok_or_else(|| {
                    format!(
                        "--build-number takes a whole number from 1 to 2100000000 (Android's \
                         largest version code), not `{text}`"
                    )
                })?;
            crate::set_once(&mut variant.build_number, number, "--build-number")?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// A define's key becomes part of an environment variable's name and of the code's
/// `frus::define!("KEY")`: letters, digits and `_`, not starting with a digit.
fn check_key(key: &str) -> Result<(), String> {
    let ok = key
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "a define's key is letters, digits and `_` (not starting with a digit): `{key}`"
        ))
    }
}

/// What the flags resolve to for one application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub mode: Option<Mode>,
    pub flavor: Option<Flavor>,
    /// Every define, the flavor's first, then the project's `.env` files', then the files'
    /// given on the line, then the flags': later wins.
    pub defines: Vec<(String, String)>,
    /// The project's `.env` files read (milestone 965), by name, in the order read.
    pub env_files: Vec<String>,
    /// Its encrypted `.env` files not read because the plain file is there (milestone 1004).
    pub env_files_aside: Vec<String>,
    /// The cargo features to turn on.
    pub features: Vec<String>,
    /// `--build-name`, when given.
    pub build_name: Option<String>,
    /// `--build-number`, when given.
    pub build_number: Option<u32>,
}

impl Variant {
    /// Applies the flags to `project`: its variant, and its Android application id. Reads the
    /// define files, relative to `here`.
    pub(crate) fn apply(
        &self,
        mode: Mode,
        project: &mut Project,
        here: &Path,
    ) -> Result<(), String> {
        let flavor = match &self.flavor {
            None => None,
            Some(name) => Some(
                project
                    .flavors
                    .iter()
                    .find(|f| &f.name == name)
                    .cloned()
                    .ok_or_else(|| unknown_flavor(name, project))?,
            ),
        };
        let mut defines: Vec<(String, String)> = Vec::new();
        fn put(defines: &mut Vec<(String, String)>, key: String, value: String) {
            defines.retain(|(k, _)| *k != key);
            defines.push((key, value));
        }
        if let Some(flavor) = &flavor {
            for (key, value) in &flavor.defines {
                check_key(key).map_err(|e| format!("flavor `{}`: {e}", flavor.name))?;
                put(&mut defines, key.clone(), value.clone());
            }
        }
        // The project's own files (milestone 965): the shared `.env`, then the flavor's, which
        // is more particular. Both sit beneath what the line gives. A file's `$NAME` reads what
        // was given before it (milestone 1003).
        let (env_files, env_files_aside) =
            env_files(&project.root, flavor.as_ref().map(|f| f.name.as_str()))?;
        for name in &env_files {
            for (key, value) in read_define_file(&project.root.join(name), None, &defines)? {
                put(&mut defines, key, value);
            }
        }
        // The files first, then the single values, whatever their order on the line: a value
        // typed on the line is the one meant.
        for define in &self.defines {
            if let Define::File(path) = define {
                let path = if path.is_absolute() {
                    path.clone()
                } else {
                    here.join(path)
                };
                for (key, value) in read_define_file(&path, Some("--define-from-file"), &defines)? {
                    put(&mut defines, key, value);
                }
            }
        }
        for define in &self.defines {
            if let Define::Value(key, value) = define {
                put(&mut defines, key.clone(), value.clone());
            }
        }
        let features = match &flavor {
            Some(Flavor {
                features: Some(list),
                ..
            }) => list.clone(),
            Some(flavor) if project.features.contains(&flavor.name) => vec![flavor.name.clone()],
            _ => Vec::new(),
        };
        for feature in &features {
            if !project.features.contains(feature) {
                return Err(format!(
                    "the flavor turns on the feature `{feature}`, which {} does not declare in \
                     [features]",
                    project.package
                ));
            }
        }
        if let Some(suffix) = flavor.as_ref().and_then(|f| f.id_suffix.as_deref()) {
            project.android_package.push_str(suffix);
        }
        project.variant = Resolved {
            mode: Some(mode),
            flavor,
            defines,
            env_files,
            env_files_aside,
            features,
            build_name: self.build_name.clone(),
            build_number: self.build_number,
        };
        Ok(())
    }
}

/// The spellings of the flavors almost every application has: a flavor's file can have any
/// name of its group (milestones 965, 1003).
pub(crate) const FLAVOR_FILE_ALIASES: [&[&str]; 3] = [
    &["dev", "development"],
    &["prod", "production"],
    &["staging", "stage", "stg"],
];

/// The names `flavor`'s file can have: `<flavor>` first, then the other spellings of its group.
pub(crate) fn flavor_spellings(flavor: &str) -> Vec<&str> {
    let mut names = vec![flavor];
    for group in FLAVOR_FILE_ALIASES {
        if group.contains(&flavor) {
            names.extend(group.iter().copied().filter(|name| *name != flavor));
        }
    }
    names
}

/// The `.env` files of the project in `root` that a build of `flavor` reads, in the order they
/// are read: `.env` when there is one, then the flavor's (`.env.dev`, or `.env.development`
/// for `dev`; `.env.prod` or `.env.production`; `.env.staging`, `.env.stage` or `.env.stg`).
///
/// Each may be encrypted (milestone 1004): `.env.prod.encrypted` is read when there is no
/// `.env.prod`. When both are there, the plain file is the one read, and the encrypted one is
/// answered second, set aside, so the build can say so.
pub(crate) fn env_files(
    root: &Path,
    flavor: Option<&str>,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut files = Vec::new();
    let mut aside = Vec::new();
    let mut slot = |names: Vec<String>, what: &str| -> Result<(), String> {
        let suffix = crate::env_crypto::SUFFIX;
        let present = |list: Vec<String>| -> Vec<String> {
            list.into_iter()
                .filter(|name| root.join(name).is_file())
                .collect()
        };
        let plain = present(names.clone());
        let encrypted = present(names.iter().map(|n| format!("{n}{suffix}")).collect());
        let chosen = if plain.is_empty() { &encrypted } else { &plain };
        if chosen.len() > 1 {
            return Err(format!(
                "{what} has two files, {}: keep one",
                chosen.join(" and ")
            ));
        }
        files.extend(chosen.iter().cloned());
        if !plain.is_empty() {
            aside.extend(encrypted);
        }
        Ok(())
    };
    slot(vec![".env".to_string()], "the build")?;
    if let Some(flavor) = flavor {
        let names = flavor_spellings(flavor)
            .into_iter()
            .map(|name| format!(".env.{name}"))
            .collect();
        slot(names, &format!("the flavor `{flavor}`"))?;
    }
    Ok((files, aside))
}

/// Says which of the project's `.env` files the build reads, so a value's source is never a
/// guess.
pub(crate) fn say_env_files(project: &Project) {
    let files = &project.variant.env_files;
    if !files.is_empty() {
        crate::report::say(&format!("Defines read from {}.", files.join(", ")));
    }
    for aside in &project.variant.env_files_aside {
        let plain = aside
            .strip_suffix(crate::env_crypto::SUFFIX)
            .unwrap_or(aside);
        crate::report::say(&format!(
            "{aside} is not read: {plain}, its plain text, is there."
        ));
    }
}

fn unknown_flavor(name: &str, project: &Project) -> String {
    let declared: Vec<_> = project.flavors.iter().map(|f| f.name.as_str()).collect();
    if declared.is_empty() {
        format!(
            "{} declares no flavor `{name}`: add a [package.metadata.frus.flavors.{name}] table \
             to its Cargo.toml (see docs/guide/build-variants.md)",
            project.package
        )
    } else {
        format!(
            "{} declares no flavor `{name}`; its flavors: {}",
            project.package,
            declared.join(", ")
        )
    }
}

/// The defines a file gives: a JSON object (`{"API_URL": "…", "RETRIES": 3}`) or a `.env` file
/// (`API_URL=…`, `#` comments, values optionally quoted).
///
/// `source` names where the file came from in what goes wrong: the flag, or none for the
/// project's own `.env` files. `earlier` is what was given before the file, which its `$NAME`
/// can read.
pub(crate) fn read_define_file(
    path: &Path,
    source: Option<&str>,
    earlier: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let at = || match source {
        Some(flag) => format!("{flag} {}", path.display()),
        None => path.display().to_string(),
    };
    // An encrypted file (milestone 1004) is decrypted in memory; its plain text never touches
    // the disk.
    let text = if crate::env_crypto::is_encrypted(path) {
        crate::env_crypto::decrypt_for_build(path)
    } else {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
    .map_err(|e| format!("{}: {e}", at()))?;
    let is_json = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || text.trim_start().starts_with('{');
    let pairs = if is_json {
        defines_from_json(&text)
    } else {
        defines_from_env_after(&text, earlier)
    }
    .map_err(|e| format!("{}: {e}", at()))?;
    for (key, _) in &pairs {
        check_key(key).map_err(|e| format!("{}: {e}", at()))?;
    }
    Ok(pairs)
}

fn defines_from_json(text: &str) -> Result<Vec<(String, String)>, String> {
    use crate::json::Value;
    let text = text.trim_start_matches('\u{feff}');
    match crate::json::parse(text)? {
        Value::Object(members) => members
            .into_iter()
            .map(|(key, value)| {
                let value = match value {
                    Value::String(s) => s,
                    Value::Bool(b) => b.to_string(),
                    Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => {
                        format!("{}", n as i64)
                    }
                    Value::Number(n) => n.to_string(),
                    _ => return Err(format!("`{key}` is not a string, a number or a boolean")),
                };
                Ok((key, value))
            })
            .collect(),
        _ => Err("the file is not a JSON object".into()),
    }
}

/// The defines of a `.env` file on its own: see [`defines_from_env_after`].
pub(crate) fn defines_from_env(text: &str) -> Result<Vec<(String, String)>, String> {
    defines_from_env_after(text, &[])
}

/// The defines of a `.env` file (milestones 965, 1003), read with the rules of the dotenv files
/// the other tools of an application read:
///
/// - `KEY=value`, the spaces around the key and the value taken off; `export KEY=value` too, so
///   the file can be sourced by a shell;
/// - a line starting with `#` is a comment, and so is the rest of a line from a `#` that starts
///   the value or follows a space: `URL=https://a/#/b` keeps its `#`;
/// - in single quotes the text is taken as it is (`\'` is a quote);
/// - in double quotes `\"` is a quote, `\n` a line break, and the value may run over several
///   lines until its closing quote;
/// - outside single quotes, `$NAME` and `${NAME}` are replaced by a value given above it, in the
///   same file or in `earlier` (the sources read before it); a name given nowhere is empty;
///   `\$` is a dollar;
/// - a key given twice in the same file keeps its first value.
///
/// A line that is not `KEY=value`, a quote that is not closed and text after a closing quote
/// are errors that name the line, so a mistyped file never gives a value nobody wrote.
pub(crate) fn defines_from_env_after(
    text: &str,
    earlier: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut next = 0;
    while next < lines.len() {
        let number = next + 1;
        let line = lines[next].trim();
        next += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = match line.strip_prefix("export") {
            Some(rest) if rest.starts_with([' ', '\t']) => rest.trim_start(),
            _ => line,
        };
        let (key, rhs) = line
            .split_once('=')
            .ok_or_else(|| format!("line {number}: KEY=VALUE expected"))?;
        let key = key.trim().to_string();
        let rhs = rhs.trim_start();
        let value = match rhs.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let mut body = rhs[1..].to_string();
                let close = loop {
                    if let Some(at) = closing_quote(&body, quote) {
                        break at;
                    }
                    // Only a double-quoted value runs on to the next line.
                    if quote == '\'' || next == lines.len() {
                        return Err(format!(
                            "line {number}: the quote that opens the value of `{key}` is not \
                             closed"
                        ));
                    }
                    body.push('\n');
                    body.push_str(lines[next]);
                    next += 1;
                };
                let rest = body[close + 1..].trim();
                if !rest.is_empty() && !rest.starts_with('#') {
                    return Err(format!(
                        "line {number}: `{rest}` after the closing quote of `{key}`'s value"
                    ));
                }
                let inner = &body[..close];
                if quote == '\'' {
                    inner.replace("\\'", "'")
                } else {
                    let unescaped = inner.replace("\\\"", "\"").replace("\\n", "\n");
                    interpolate(&unescaped, &pairs, earlier)
                }
            }
            _ => {
                let end = comment_start(rhs).unwrap_or(rhs.len());
                interpolate(rhs[..end].trim(), &pairs, earlier)
            }
        };
        if !pairs.iter().any(|(k, _)| *k == key) {
            pairs.push((key, value));
        }
    }
    Ok(pairs)
}

/// Where the quote closing a value that opened with `quote` is in `body` (the value's text
/// after the opening quote): the first one not just after a backslash.
fn closing_quote(body: &str, quote: char) -> Option<usize> {
    let mut previous = None;
    for (at, c) in body.char_indices() {
        if c == quote && previous != Some('\\') {
            return Some(at);
        }
        previous = Some(c);
    }
    None
}

/// Where the comment in an unquoted value starts: a `#` that starts it or follows a space.
fn comment_start(value: &str) -> Option<usize> {
    let mut previous: Option<char> = None;
    for (at, c) in value.char_indices() {
        if c == '#' && previous.is_none_or(char::is_whitespace) {
            return Some(at);
        }
        previous = Some(c);
    }
    None
}

/// `value` with `$NAME` and `${NAME}` replaced by the value of `NAME` given above: in the same
/// file (`pairs`, where the first value counts), else in the sources read before it
/// (`earlier`, where the last counts). A name given nowhere is empty, and `\$` is a dollar.
fn interpolate(value: &str, pairs: &[(String, String)], earlier: &[(String, String)]) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && chars.get(i + 1) == Some(&'$') {
            out.push('$');
            i += 2;
            continue;
        }
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        let braced = chars.get(i + 1) == Some(&'{');
        let start = i + 1 + usize::from(braced);
        let starts_name = chars
            .get(start)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_');
        if !starts_name {
            out.push('$');
            i += 1;
            continue;
        }
        let mut end = start;
        while chars
            .get(end)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            end += 1;
        }
        let name: String = chars[start..end].iter().collect();
        let found = pairs
            .iter()
            .find(|(k, _)| *k == name)
            .or_else(|| earlier.iter().rev().find(|(k, _)| *k == name));
        if let Some((_, value)) = found {
            out.push_str(value);
        }
        i = end;
        if braced && chars.get(i) == Some(&'}') {
            i += 1;
        }
    }
    out
}

/// The variables every environment variable this module sets starts with.
const DEFINE_PREFIX: &str = "FRUS_DEFINE_";

/// The environment of every build this process starts, for `project`'s variant: set here, in
/// the process, so that cargo, cargo-apk, the hot-reload engine and the web build all inherit
/// it. Called once, before any build.
pub(crate) fn export(project: &Project) {
    for (name, value) in environment(project) {
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
}

/// What [`export`] sets (`Some`) and clears (`None`).
pub(crate) fn environment(project: &Project) -> Vec<(String, Option<String>)> {
    let variant = &project.variant;
    let mut vars = vec![
        (
            "FRUS_BUILD_MODE".to_string(),
            (variant.mode == Some(Mode::Profile)).then(|| "profile".to_string()),
        ),
        (
            "FRUS_FLAVOR".to_string(),
            variant.flavor.as_ref().map(|f| f.name.clone()),
        ),
        ("FRUS_BUILD_NAME".to_string(), variant.build_name.clone()),
        (
            "FRUS_BUILD_NUMBER".to_string(),
            variant.build_number.map(|n| n.to_string()),
        ),
    ];
    for (key, value) in &variant.defines {
        vars.push((format!("{DEFINE_PREFIX}{key}"), Some(value.clone())));
    }
    // A project made before `frus run --profile` existed has no `[profile.profile]`: cargo is
    // given the same one through its environment.
    if variant.mode == Some(Mode::Profile) && !project.has_profile_profile {
        for (key, value) in PROFILE_PROFILE {
            vars.push((
                format!(
                    "CARGO_PROFILE_PROFILE_{}",
                    key.to_uppercase().replace('-', "_")
                ),
                Some(value.to_string()),
            ));
        }
    }
    vars
}

/// The `profile` cargo profile: a release build that keeps what a profiler reads.
pub(crate) const PROFILE_PROFILE: [(&str, &str); 3] = [
    ("inherits", "release"),
    ("strip", "false"),
    ("debug", "line-tables-only"),
];

impl Project {
    /// The version people see: `--build-name`, or the manifest's without its build metadata.
    pub(crate) fn version_name(&self) -> String {
        if let Some(name) = &self.variant.build_name {
            return name.clone();
        }
        let version = self.version.as_deref().unwrap_or("0.1.0");
        version.split('+').next().unwrap_or(version).to_string()
    }

    /// The number stores order releases by, when one is given: `--build-number`, or the
    /// manifest version's build metadata (`1.2.3+42`).
    pub(crate) fn build_number(&self) -> Option<u32> {
        self.variant.build_number.or_else(|| {
            self.version
                .as_deref()
                .and_then(|v| v.split_once('+'))
                .and_then(|(_, meta)| meta.parse().ok())
        })
    }

    /// Android's version code: the build number, or what cargo-apk derives from the version
    /// (`1 << 24 | major << 16 | minor << 8 | patch`) when there is none.
    pub(crate) fn version_code(&self) -> u32 {
        self.build_number()
            .unwrap_or_else(|| derived_version_code(&self.version_name()))
    }

    /// The name people see: the flavor's `app_name`, the Android label, or the package's name.
    pub(crate) fn display_name(&self) -> String {
        self.variant
            .flavor
            .as_ref()
            .and_then(|f| f.app_name.clone())
            .or_else(|| self.label.clone())
            .unwrap_or_else(|| self.package.clone())
    }

    /// Whether the Android package must say more than cargo-apk writes: another id, label,
    /// version or resources.
    pub(crate) fn android_overrides(&self) -> bool {
        let flavor = self.variant.flavor.as_ref();
        flavor
            .is_some_and(|f| f.app_name.is_some() || f.id_suffix.is_some() || f.resources.is_some())
            || self.variant.build_name.is_some()
            || self.build_number().is_some()
    }

    /// The cargo arguments the variant adds: `--features …`.
    pub(crate) fn feature_args(&self) -> Vec<String> {
        if self.variant.features.is_empty() {
            Vec::new()
        } else {
            vec!["--features".into(), self.variant.features.join(",")]
        }
    }
}

/// cargo-apk's version code for a version: `1.2.3` → `1 << 24 | 1 << 16 | 2 << 8 | 3`.
pub(crate) fn derived_version_code(version: &str) -> u32 {
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u32>().unwrap_or(0).min(255));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    1 << 24 | major << 16 | minor << 8 | patch
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<(Variant, Option<Mode>), String> {
        let mut variant = Variant::default();
        let mut mode = None;
        let mut args = line.split_whitespace().map(str::to_string);
        while let Some(arg) = args.next() {
            let (flag, inline) = match arg.split_once('=') {
                Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
                _ => (arg.clone(), None),
            };
            let has_inline = inline.is_some();
            let mut value = |flag: &str| match &inline {
                Some(v) => Ok(v.clone()),
                None => args.next().ok_or_else(|| format!("{flag} needs a value")),
            };
            if !parse_flag(&flag, has_inline, &mut value, &mut variant, &mut mode)? {
                return Err(format!("not ours: {flag}"));
            }
        }
        Ok((variant, mode))
    }

    #[test]
    fn the_shared_flags_are_read() {
        let (variant, mode) = parse(
            "--profile --flavor dev --define API_URL=https://x.y/?a=b --define=EMPTY= \
             --define-from-file env/dev.json --build-name 1.2.3 --build-number=42",
        )
        .unwrap();
        assert_eq!(mode, Some(Mode::Profile));
        assert_eq!(variant.flavor.as_deref(), Some("dev"));
        assert_eq!(
            variant.defines,
            [
                Define::Value("API_URL".into(), "https://x.y/?a=b".into()),
                Define::Value("EMPTY".into(), String::new()),
                Define::File("env/dev.json".into()),
            ]
        );
        assert_eq!(variant.build_name.as_deref(), Some("1.2.3"));
        assert_eq!(variant.build_number, Some(42));
        // The leading toolkit's spelling is understood too.
        assert!(parse("--dart-define A=1").is_ok());
        assert_eq!(parse("--release --release").unwrap().1, Some(Mode::Release));
    }

    #[test]
    fn mistakes_are_named() {
        let error = |line| parse(line).unwrap_err();
        assert!(error("--debug --release").contains("one mode at a time"));
        assert!(error("--profile --release").contains("one mode at a time"));
        assert!(error("--define NOVALUE").contains("KEY=VALUE"));
        assert!(error("--define 1A=x").contains("letters, digits"));
        assert!(error("--define A-B=x").contains("letters, digits"));
        assert!(error("--build-number 0").contains("whole number"));
        assert!(error("--build-number x").contains("whole number"));
        assert!(error("--build-number 2100000001").contains("whole number"));
        assert!(error("--flavor a --flavor b").contains("given twice"));
        assert!(error("--flavor a.b").contains("--flavor takes"));
        assert!(error("--flavor").contains("needs a value"));
        assert!(error("--profile=yes").contains("not ours"));
    }

    const MANIFEST: &str = r#"
[package]
name = "app"
version = "1.4.2+17"

[features]
dev = []
staging = []
"mock-api" = []

[package.metadata.android]
package = "com.acme.app"

[package.metadata.android.application]
label = "Acme"

[package.metadata.frus.flavors.dev]
app_name = "Acme Dev"
application_id_suffix = ".dev"
resources = "flavors/dev/res"
features = ["dev", "mock-api"]

[package.metadata.frus.flavors.dev.defines]
API_URL = "https://dev.acme.com"  # the test server
RETRIES = 3
VERBOSE = true

[package.metadata.frus.flavors.staging]

[package.metadata.frus.flavors.prod]
"#;

    fn project() -> Project {
        Project::from_manifest(Path::new("."), MANIFEST).unwrap()
    }

    #[test]
    fn flavors_are_read_from_the_manifest() {
        let project = project();
        let names: Vec<_> = project.flavors.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["dev", "staging", "prod"]);
        let dev = &project.flavors[0];
        assert_eq!(dev.app_name.as_deref(), Some("Acme Dev"));
        assert_eq!(dev.id_suffix.as_deref(), Some(".dev"));
        assert_eq!(dev.resources.as_deref(), Some("flavors/dev/res"));
        assert_eq!(
            dev.features.as_deref(),
            Some(&["dev".to_string(), "mock-api".to_string()][..])
        );
        assert_eq!(
            dev.defines,
            [
                ("API_URL".to_string(), "https://dev.acme.com".to_string()),
                ("RETRIES".to_string(), "3".to_string()),
                ("VERBOSE".to_string(), "true".to_string()),
            ]
        );
        assert_eq!(project.features, ["dev", "staging", "mock-api"]);
        assert_eq!(project.label.as_deref(), Some("Acme"));
    }

    #[test]
    fn a_flavor_changes_the_id_the_name_the_features_and_the_defines() {
        let mut project = project();
        let (variant, _) =
            parse("--flavor dev --define API_URL=https://mine --define X=1").unwrap();
        variant
            .apply(Mode::Debug, &mut project, Path::new("."))
            .unwrap();
        assert_eq!(project.android_package, "com.acme.app.dev");
        assert_eq!(project.display_name(), "Acme Dev");
        assert_eq!(project.feature_args(), ["--features", "dev,mock-api"]);
        // The flag wins over the flavor's value, and keeps its own place.
        assert_eq!(
            project.variant.defines,
            [
                ("RETRIES".to_string(), "3".to_string()),
                ("VERBOSE".to_string(), "true".to_string()),
                ("API_URL".to_string(), "https://mine".to_string()),
                ("X".to_string(), "1".to_string()),
            ]
        );
        assert!(project.android_overrides());

        // A flavor without a features list turns on the feature of its name, if there is one.
        let mut staging = self::project();
        let (variant, _) = parse("--flavor staging").unwrap();
        variant
            .apply(Mode::Release, &mut staging, Path::new("."))
            .unwrap();
        assert_eq!(staging.feature_args(), ["--features", "staging"]);
        assert_eq!(staging.android_package, "com.acme.app");
        assert_eq!(staging.display_name(), "Acme");
        let mut prod = self::project();
        let (variant, _) = parse("--flavor prod").unwrap();
        variant
            .apply(Mode::Release, &mut prod, Path::new("."))
            .unwrap();
        assert!(prod.feature_args().is_empty());

        let mut unknown = self::project();
        let (variant, _) = parse("--flavor qa").unwrap();
        let error = variant
            .apply(Mode::Debug, &mut unknown, Path::new("."))
            .unwrap_err();
        assert!(error.contains("dev, staging, prod"), "{error}");
    }

    #[test]
    fn the_environment_carries_the_variant() {
        let mut project = project();
        let (variant, _) = parse("--flavor dev --build-name 2.0.0 --build-number 7").unwrap();
        variant
            .apply(Mode::Profile, &mut project, Path::new("."))
            .unwrap();
        let env = environment(&project);
        let get = |name: &str| {
            env.iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("{name} is not in {env:?}"))
        };
        assert_eq!(get("FRUS_BUILD_MODE").as_deref(), Some("profile"));
        assert_eq!(get("FRUS_FLAVOR").as_deref(), Some("dev"));
        assert_eq!(get("FRUS_BUILD_NAME").as_deref(), Some("2.0.0"));
        assert_eq!(get("FRUS_BUILD_NUMBER").as_deref(), Some("7"));
        assert_eq!(
            get("FRUS_DEFINE_API_URL").as_deref(),
            Some("https://dev.acme.com")
        );
        // No `[profile.profile]` in this manifest: cargo gets it from the environment.
        assert_eq!(
            get("CARGO_PROFILE_PROFILE_INHERITS").as_deref(),
            Some("release")
        );

        // A plain debug build clears what an earlier variant may have left.
        let mut plain = self::project();
        Variant::default()
            .apply(Mode::Debug, &mut plain, Path::new("."))
            .unwrap();
        let env = environment(&plain);
        assert!(env
            .iter()
            .all(|(n, v)| v.is_none() || n.starts_with(DEFINE_PREFIX)));
        assert!(!env.iter().any(|(n, _)| n.starts_with("CARGO_PROFILE")));
    }

    #[test]
    fn versions_come_from_the_flags_then_the_manifest() {
        let mut project = project();
        Variant::default()
            .apply(Mode::Release, &mut project, Path::new("."))
            .unwrap();
        assert_eq!(project.version_name(), "1.4.2");
        assert_eq!(project.build_number(), Some(17));
        assert_eq!(project.version_code(), 17);
        let (variant, _) = parse("--build-name 3.0.1").unwrap();
        variant
            .apply(Mode::Release, &mut project, Path::new("."))
            .unwrap();
        assert_eq!(project.version_name(), "3.0.1");
        assert_eq!(project.version_code(), 17, "the manifest's number stays");
        project.version = Some("3.0.1".into());
        assert_eq!(project.version_code(), derived_version_code("3.0.1"));
        assert_eq!(derived_version_code("3.0.1"), (1 << 24) | (3 << 16) | 1);
        assert_eq!(derived_version_code("0.1.0-beta.2"), (1 << 24) | (1 << 8));
    }

    #[test]
    fn define_files_are_json_or_env() {
        let json = defines_from_json(
            "\u{feff}{\"API_URL\": \"https://a\", \"RETRIES\": 3, \"RATE\": 0.5, \"ON\": true}",
        )
        .unwrap();
        assert_eq!(
            json,
            [
                ("API_URL".to_string(), "https://a".to_string()),
                ("RETRIES".to_string(), "3".to_string()),
                ("RATE".to_string(), "0.5".to_string()),
                ("ON".to_string(), "true".to_string()),
            ]
        );
        assert!(defines_from_json("[1]").is_err());
        assert!(defines_from_json("{\"A\": [1]}").is_err());
        let env = defines_from_env(
            "# comment\n\nAPI_URL=https://a?b=c\nexport NAME=\"Ada Lovelace\"\nQUOTED='x # y'\nTRAIL=v # note\n",
        )
        .unwrap();
        assert_eq!(
            env,
            [
                ("API_URL".to_string(), "https://a?b=c".to_string()),
                ("NAME".to_string(), "Ada Lovelace".to_string()),
                ("QUOTED".to_string(), "x # y".to_string()),
                ("TRAIL".to_string(), "v".to_string()),
            ]
        );
        assert!(defines_from_env("JUSTAWORD").is_err());
    }

    /// The pairs of `text`, as `(&str, &str)` for short assertions.
    fn env_pairs(text: &str) -> Vec<(String, String)> {
        defines_from_env(text).unwrap_or_else(|e| panic!("{e}: {text:?}"))
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn env_files_read_like_dotenv() {
        // Comments: a whole line, or from a `#` that starts the value or follows a space.
        assert_eq!(
            env_pairs(
                "# top\n  # indented\nURL=https://a/#/b\nTRAIL=v # note\nTAB=v\t# note\nEMPTY=#c\n"
            ),
            pairs(&[
                ("URL", "https://a/#/b"),
                ("TRAIL", "v"),
                ("TAB", "v"),
                ("EMPTY", "")
            ])
        );
        // `export`, spaces around the key and the value, an empty value, `=` inside the value.
        assert_eq!(
            env_pairs("export A=1\nexport\tB=2\n  C  =  three words  \nD=\nE=a=b\nexporter=x\n"),
            pairs(&[
                ("A", "1"),
                ("B", "2"),
                ("C", "three words"),
                ("D", ""),
                ("E", "a=b"),
                ("exporter", "x")
            ])
        );
        // Single quotes: as written; `\'` is a quote; `#` and `$` stay.
        assert_eq!(
            env_pairs("A='x # y $HOME \\n'\nB='it\\'s'\nC=''\nD='a' # note\n"),
            pairs(&[
                ("A", "x # y $HOME \\n"),
                ("B", "it's"),
                ("C", ""),
                ("D", "a")
            ])
        );
        // Double quotes: `\"` and `\n`; other backslashes stay; a comment after the quote.
        assert_eq!(
            env_pairs("A=\"say \\\"hi\\\"\\nbye\"\nB=\"C:\\\\tmp\" # note\nC=\"\"\nD=\"# kept\"\n"),
            pairs(&[
                ("A", "say \"hi\"\nbye"),
                ("B", "C:\\\\tmp"),
                ("C", ""),
                ("D", "# kept")
            ])
        );
        // A double-quoted value runs over lines, as written, until its quote.
        assert_eq!(
            env_pairs("KEY=\"-----BEGIN-----\n  line two\n-----END-----\"\nNEXT=1\n"),
            pairs(&[
                ("KEY", "-----BEGIN-----\n  line two\n-----END-----"),
                ("NEXT", "1")
            ])
        );
        // `$NAME` and `${NAME}` read a value above; unknown is empty; `\$` is a dollar; a
        // lone `$` stays; single quotes do not interpolate.
        assert_eq!(
            env_pairs(
                "HOST=api.example.com\nURL=https://$HOST/v1\nB=\"${HOST}:443\"\nU=[$NOPE]\n\
                 P=\\$HOST\nCOST=5$\nS='$HOST'\nN=${HOST}x\n"
            ),
            pairs(&[
                ("HOST", "api.example.com"),
                ("URL", "https://api.example.com/v1"),
                ("B", "api.example.com:443"),
                ("U", "[]"),
                ("P", "$HOST"),
                ("COST", "5$"),
                ("S", "$HOST"),
                ("N", "api.example.comx")
            ])
        );
        // The first of two values of one key counts, in the file and for `$NAME`.
        assert_eq!(
            env_pairs("A=first\nA=second\nB=$A\n"),
            pairs(&[("A", "first"), ("B", "first")])
        );
        // A byte-order mark and Windows line ends.
        assert_eq!(
            env_pairs("\u{feff}A=1\r\nB=\"two\"\r\n"),
            pairs(&[("A", "1"), ("B", "two")])
        );
    }

    #[test]
    fn a_mistyped_env_file_is_an_error_naming_its_line() {
        let error = |text: &str| defines_from_env(text).unwrap_err();
        assert_eq!(error("A=1\nJUSTAWORD\n"), "line 2: KEY=VALUE expected");
        let open = error("A=1\nB=\"never closed\nC=3\n");
        assert!(
            open.starts_with("line 2:") && open.contains("not closed"),
            "{open}"
        );
        let open = error("A='one line\nonly'\n");
        assert!(
            open.starts_with("line 1:") && open.contains("not closed"),
            "{open}"
        );
        let after = error("A=\"x\" y\n");
        assert!(after.contains("`y` after the closing quote"), "{after}");
    }

    #[test]
    fn a_file_reads_the_values_given_before_it() {
        let earlier = pairs(&[("HOST", "base"), ("HOST", "later-wins")]);
        assert_eq!(
            defines_from_env_after("URL=https://$HOST\nHOST=mine\nAGAIN=$HOST\n", &earlier)
                .unwrap(),
            pairs(&[
                ("URL", "https://later-wins"),
                ("HOST", "mine"),
                ("AGAIN", "mine")
            ])
        );

        // Through a build: `.env.dev` reads `.env`'s value.
        let (dir, mut project) = project_in("interpolate");
        std::fs::write(dir.join(".env"), "HOST=api.example.com\n").unwrap();
        std::fs::write(dir.join(".env.dev"), "API_URL=https://dev.$HOST/v1\n").unwrap();
        let (variant, _) = parse("--flavor dev").unwrap();
        variant.apply(Mode::Debug, &mut project, &dir).unwrap();
        assert_eq!(
            define(&project, "API_URL"),
            Some("https://dev.api.example.com/v1")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn staging_has_three_spellings() {
        assert_eq!(flavor_spellings("stg"), ["stg", "staging", "stage"]);
        assert_eq!(flavor_spellings("development"), ["development", "dev"]);
        assert_eq!(flavor_spellings("qa"), ["qa"]);
        let (dir, mut project) = project_in("staging");
        std::fs::write(dir.join(".env.stg"), "API_URL=stg\n").unwrap();
        let (variant, _) = parse("--flavor staging").unwrap();
        variant.apply(Mode::Debug, &mut project, &dir).unwrap();
        assert_eq!(project.variant.env_files, [".env.stg"]);
        assert_eq!(define(&project, "API_URL"), Some("stg"));
        std::fs::write(dir.join(".env.stage"), "API_URL=stage\n").unwrap();
        let error = variant.apply(Mode::Debug, &mut project, &dir).unwrap_err();
        assert!(error.contains(".env.stage and .env.stg"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_then_the_flags_decide() {
        let dir = std::env::temp_dir().join(format!("frus-defines-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dev.env"), "API_URL=from-file\nONLY_FILE=1\n").unwrap();
        let mut project = project();
        let (variant, _) = parse("--define API_URL=from-flag --define-from-file dev.env").unwrap();
        variant.apply(Mode::Debug, &mut project, &dir).unwrap();
        let get = |k: &str| {
            project
                .variant
                .defines
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("API_URL"), Some("from-flag"));
        assert_eq!(get("ONLY_FILE"), Some("1"));
        let (missing, _) = parse("--define-from-file nope.json").unwrap();
        assert!(missing
            .apply(Mode::Debug, &mut self::project(), &dir)
            .unwrap_err()
            .contains("nope.json"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A project in a directory of its own, for its `.env` files.
    fn project_in(name: &str) -> (PathBuf, Project) {
        let dir =
            std::env::temp_dir().join(format!("frus-env-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = Project::from_manifest(&dir, MANIFEST).unwrap();
        (dir, project)
    }

    fn define<'a>(project: &'a Project, key: &str) -> Option<&'a str> {
        project
            .variant
            .defines
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn the_project_s_env_files_sit_between_the_flavor_and_the_line() {
        let (dir, mut project) = project_in("order");
        std::fs::write(
            dir.join(".env"),
            "SHARED=base\nAPI_URL=from-env\nRETRIES=4\n",
        )
        .unwrap();
        std::fs::write(dir.join(".env.dev"), "API_URL=from-env-dev\nONLY_DEV=1\n").unwrap();
        std::fs::write(dir.join("line.env"), "ONLY_DEV=from-line-file\n").unwrap();
        let (variant, _) =
            parse("--flavor dev --define-from-file line.env --define SHARED=typed").unwrap();
        variant.apply(Mode::Debug, &mut project, &dir).unwrap();
        assert_eq!(project.variant.env_files, [".env", ".env.dev"]);
        // The flavor's table < `.env` < `.env.dev` < the file on the line < the flag.
        assert_eq!(define(&project, "VERBOSE"), Some("true"), "the table's own");
        assert_eq!(
            define(&project, "RETRIES"),
            Some("4"),
            ".env over the table"
        );
        assert_eq!(define(&project, "API_URL"), Some("from-env-dev"));
        assert_eq!(define(&project, "ONLY_DEV"), Some("from-line-file"));
        assert_eq!(define(&project, "SHARED"), Some("typed"));

        // No flavor: the shared file alone.
        let mut plain = Project::from_manifest(&dir, MANIFEST).unwrap();
        Variant::default()
            .apply(Mode::Debug, &mut plain, &dir)
            .unwrap();
        assert_eq!(plain.variant.env_files, [".env"]);
        assert_eq!(define(&plain, "API_URL"), Some("from-env"));
        assert_eq!(define(&plain, "ONLY_DEV"), None);

        // Another flavor does not read dev's file.
        let mut staging = Project::from_manifest(&dir, MANIFEST).unwrap();
        let (variant, _) = parse("--flavor staging").unwrap();
        variant.apply(Mode::Debug, &mut staging, &dir).unwrap();
        assert_eq!(staging.variant.env_files, [".env"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_flavor_s_file_has_its_long_or_short_name() {
        let (dir, mut project) = project_in("alias");
        std::fs::write(dir.join(".env.development"), "API_URL=long\n").unwrap();
        let (variant, _) = parse("--flavor dev").unwrap();
        variant.apply(Mode::Debug, &mut project, &dir).unwrap();
        assert_eq!(project.variant.env_files, [".env.development"]);
        assert_eq!(define(&project, "API_URL"), Some("long"));

        std::fs::write(dir.join(".env.prod"), "API_URL=short\n").unwrap();
        assert_eq!(
            env_files(&dir, Some("production")).unwrap().0,
            [".env.prod"]
        );
        assert_eq!(env_files(&dir, Some("prod")).unwrap().0, [".env.prod"]);
        assert!(env_files(&dir, Some("staging")).unwrap().0.is_empty());

        // Both spellings: which one is meant is not a guess.
        std::fs::write(dir.join(".env.dev"), "API_URL=short\n").unwrap();
        let (variant, _) = parse("--flavor dev").unwrap();
        let error = variant.apply(Mode::Debug, &mut project, &dir).unwrap_err();
        assert!(error.contains(".env.dev and .env.development"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_broken_env_file_is_named() {
        let (dir, mut project) = project_in("broken");
        std::fs::write(dir.join(".env"), "API-URL=x\n").unwrap();
        let error = Variant::default()
            .apply(Mode::Debug, &mut project, &dir)
            .unwrap_err();
        assert!(error.contains(".env: a define's key"), "{error}");
        assert!(!error.contains("--define-from-file"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
