// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus env` (milestones 966, 1010-1012): the application's `.env` files and the keys its
//! `#[frus::env]` structs read, as the build will give them.
//!
//! - `frus env init` writes `.env.example`, every key with no value and examples of the syntax,
//!   and keeps the `.env` files out of version control (`.gitignore`), their encrypted copies in.
//! - `frus env build` writes a crate that reads every key of the `.env` files, typed and
//!   obfuscated (`env_package`).
//! - `frus env check` says, for every flavor (or the one named), which required key no source
//!   gives and which value the build would refuse, so a release machine missing a production key
//!   fails in CI, not halfway through a build.
//! - `frus env encrypt` and `frus env decrypt` write the encrypted copies and back
//!   (`env_crypto`).
//!
//! The structs are found in the sources, not compiled: `src/**/*.rs` (and the crate `frus env
//! build` wrote) is read for `#[frus::env]` (or `#[env]`), and each field's key, type,
//! `#[default]` and `Option` taken as the macro takes them. A struct with a `prefix` of its own
//! reads other variables than the defines, and is left out.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use crate::cargo::Mode;
use crate::env_crypto;
use crate::project::Project;
use crate::variant::Variant;

pub(crate) use crate::env_package::{check_package_name, PACKAGE};

/// The prefix of the defines, which a struct without `prefix = "…"` reads.
const DEFINE_PREFIX: &str = "FRUS_DEFINE_";

/// One `#[frus::env]` struct, as the sources declare it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvStruct {
    pub name: String,
    /// The file, relative to the application's root, `/`-separated.
    pub file: String,
    /// `flavor = "…"` (milestone 1013): the struct reads that flavor's values only.
    pub flavor: Option<String>,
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
    /// `frus env build` (milestones 1012, 1013).
    Build(crate::env_package::BuildOptions),
    /// `frus env encrypt` (milestone 1011).
    Encrypt(CryptoArgs),
    /// `frus env decrypt` (milestone 1011).
    Decrypt(CryptoArgs),
}

/// What `frus env encrypt` and `frus env decrypt` were given (milestone 1011).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CryptoArgs {
    /// The files named, relative to the directory `frus` runs in; none: the project's own.
    pub files: Vec<PathBuf>,
    /// `--password`.
    pub password: Option<String>,
    /// `--output`, for one file.
    pub output: Option<PathBuf>,
    /// `--force`: `decrypt` replaces a plain file that is there.
    pub force: bool,
}

pub(crate) fn command(action: Action) -> Result<std::process::ExitCode, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let project = Project::find(&here)?;
    let said = match action {
        Action::Init => {
            let structs = scan(&project.root)?;
            init(&project.root, &structs)?
        }
        Action::Check(variant) => {
            let structs = scan(&project.root)?;
            let report = check(&project, &here, &structs, &variant)?;
            print!("{}", report.text);
            return if report.ok {
                Ok(std::process::ExitCode::SUCCESS)
            } else {
                Err(report.summary)
            };
        }
        Action::Build(options) => crate::env_package::build(&project, &here, &options)?,
        Action::Encrypt(args) => encrypt(&project.root, &here, &args)?,
        Action::Decrypt(args) => decrypt(&project.root, &here, &args)?,
    };
    for line in said {
        println!("{line}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

// --- frus env encrypt, frus env decrypt -------------------------------------------------------

/// The words a `.env.<…>` file's name holds when it is no file a build reads: a template, or a
/// copy written by another tool.
const NOT_READ: [&str; 5] = ["example", "sample", "template", "decrypted", "encrypted"];

/// The project's plain `.env` files, by name: `.env` and every `.env.<name>`, templates left
/// out, in name order.
pub(crate) fn plain_env_files(root: &Path) -> Vec<String> {
    env_files_where(root, |name| {
        name == ".env"
            || name.strip_prefix(".env.").is_some_and(|rest| {
                !rest.is_empty() && !rest.split('.').any(|word| NOT_READ.contains(&word))
            })
    })
}

/// The project's encrypted `.env` files, by name, in name order.
pub(crate) fn encrypted_env_files(root: &Path) -> Vec<String> {
    env_files_where(root, |name| {
        name.strip_suffix(env_crypto::SUFFIX).is_some_and(|plain| {
            plain == ".env"
                || plain
                    .strip_prefix(".env.")
                    .is_some_and(|rest| !rest.is_empty())
        })
    })
}

fn env_files_where(root: &Path, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| keep(name))
        .collect();
    names.sort();
    names
}

/// The password a command was given: `--password`, else `FRUS_ENV_PASSWORD`; `None` when it is
/// to be asked at the terminal, an error when there is none to ask it on.
fn given_password(given: Option<&str>) -> Result<Option<String>, String> {
    if let Some(password) = given {
        return Ok(Some(password.to_string()));
    }
    match std::env::var(env_crypto::PASSWORD_VARIABLE) {
        Ok(password) if !password.is_empty() => Ok(Some(password)),
        _ if std::io::stdin().is_terminal() => Ok(None),
        _ => Err(format!(
            "give the password with --password or {}: the input is not a terminal to ask it on",
            env_crypto::PASSWORD_VARIABLE
        )),
    }
}

/// The password a command encrypts with: given, or typed twice at the terminal, so a typing
/// mistake does not lock the files away; a short one, or two that differ, are asked again
/// (milestone 1014).
fn encrypting_password(given: Option<&str>) -> Result<String, String> {
    if let Some(password) = given_password(given)? {
        env_crypto::check_password(&password)?;
        return Ok(password);
    }
    env_crypto::ask_until("Password: ", |first| {
        if let Err(why) = env_crypto::check_password(first) {
            return Ok(Err(why));
        }
        if env_crypto::ask("The same password again: ")? != first {
            return Ok(Err("the two passwords differ".to_string()));
        }
        Ok(Ok(first.to_string()))
    })
    .map_err(|why| format!("{why}: nothing was written"))
}

/// The files a command works on: those named (relative to `here`), else the project's own.
fn chosen(named: &[PathBuf], here: &Path, root: &Path, own: Vec<String>) -> Vec<PathBuf> {
    if named.is_empty() {
        own.into_iter().map(|name| root.join(name)).collect()
    } else {
        named
            .iter()
            .map(|path| {
                if path.is_absolute() {
                    path.clone()
                } else {
                    here.join(path)
                }
            })
            .collect()
    }
}

/// A path as a person reads it: relative to the project when it is inside.
fn shown(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// `frus env encrypt`: `<file>.encrypted` for each file, all or none written.
pub(crate) fn encrypt(root: &Path, here: &Path, args: &CryptoArgs) -> Result<Vec<String>, String> {
    let inputs = chosen(&args.files, here, root, plain_env_files(root));
    if inputs.is_empty() {
        return Err(
            "no .env file to encrypt: name one, or write .env or .env.<flavor> first".to_string(),
        );
    }
    let mut plain = Vec::with_capacity(inputs.len());
    for input in &inputs {
        if env_crypto::is_encrypted(input) {
            return Err(format!("{} is encrypted already", shown(input, root)));
        }
        plain.push(std::fs::read(input).map_err(|e| format!("{}: {e}", shown(input, root)))?);
    }
    let password = encrypting_password(args.password.as_deref())?;
    // Every file encrypted in memory before the first is written.
    let encrypted = env_crypto::encrypt_all(&plain, &password, env_crypto::ITERATIONS)?;
    let mut said = Vec::new();
    for (input, text) in inputs.iter().zip(encrypted) {
        let output = match &args.output {
            Some(output) if output.is_absolute() => output.clone(),
            Some(output) => here.join(output),
            None => {
                let mut name = input.as_os_str().to_owned();
                name.push(env_crypto::SUFFIX);
                PathBuf::from(name)
            }
        };
        std::fs::write(&output, text).map_err(|e| format!("{}: {e}", shown(&output, root)))?;
        said.push(format!(
            "Wrote {} (from {}).",
            shown(&output, root),
            shown(input, root)
        ));
    }
    said.push(
        "The plain files stay: a build reads a plain file before its encrypted copy. Commit the \
         .encrypted files; keep the password in your vault and in the CI's secrets \
         (FRUS_ENV_PASSWORD)."
            .to_string(),
    );
    said.extend(ensure_ignored(root)?);
    Ok(said)
}

/// `frus env decrypt`: each encrypted file written back, all or none.
pub(crate) fn decrypt(root: &Path, here: &Path, args: &CryptoArgs) -> Result<Vec<String>, String> {
    let inputs = chosen(&args.files, here, root, encrypted_env_files(root));
    if inputs.is_empty() {
        return Err("no encrypted .env file (.env*.encrypted) to decrypt".to_string());
    }
    let mut outputs = Vec::with_capacity(inputs.len());
    for input in &inputs {
        let output = match &args.output {
            Some(output) if output.is_absolute() => output.clone(),
            Some(output) => here.join(output),
            None => {
                let name = input.to_string_lossy();
                match name.strip_suffix(env_crypto::SUFFIX) {
                    Some(plain) => PathBuf::from(plain),
                    None => {
                        return Err(format!(
                            "{} does not end with {}: say where its text goes with --output",
                            shown(input, root),
                            env_crypto::SUFFIX
                        ))
                    }
                }
            }
        };
        if output.exists() && !args.force {
            return Err(format!(
                "{} is there already: --force replaces it",
                shown(&output, root)
            ));
        }
        outputs.push(output);
    }
    let mut texts = Vec::with_capacity(inputs.len());
    for input in &inputs {
        texts.push(
            std::fs::read_to_string(input).map_err(|e| format!("{}: {e}", shown(input, root)))?,
        );
    }
    // Every file decrypted in memory before the first is written. Only a password may be the
    // reason to ask again: a file that is not encrypted ends the command.
    let decrypt_all = |password: &str| -> Result<Result<Vec<Vec<u8>>, String>, String> {
        if password.is_empty() {
            return Ok(Err("the password is empty".to_string()));
        }
        let mut plain = Vec::with_capacity(texts.len());
        for (input, text) in inputs.iter().zip(&texts) {
            match env_crypto::decrypt(text, password) {
                Ok(bytes) => plain.push(bytes),
                Err(why) if why == env_crypto::WRONG => {
                    return Ok(Err(format!("{}: {why}", shown(input, root))))
                }
                Err(why) => return Err(format!("{}: {why}", shown(input, root))),
            }
        }
        Ok(Ok(plain))
    };
    let plain = match given_password(args.password.as_deref())? {
        Some(password) => decrypt_all(&password)??,
        None => env_crypto::ask_until("Password: ", decrypt_all)?,
    };
    let mut said = Vec::new();
    for ((input, output), bytes) in inputs.iter().zip(&outputs).zip(plain) {
        std::fs::write(output, bytes).map_err(|e| format!("{}: {e}", shown(output, root)))?;
        said.push(format!(
            "Wrote {} (from {}).",
            shown(output, root),
            shown(input, root)
        ));
    }
    // The plain text must not reach the repository.
    said.extend(ensure_ignored(root)?);
    Ok(said)
}

// --- Reading the sources -----------------------------------------------------------------

/// Every `#[frus::env]` struct under `root/src`, then in the crates `frus env build` wrote
/// (`packages/<name>/src`), in file order.
pub(crate) fn scan(root: &Path) -> Result<Vec<EnvStruct>, String> {
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.sort();
    for package in generated_packages(root) {
        let mut own = Vec::new();
        rust_files(&root.join(&package).join("src"), &mut own);
        own.sort();
        files.extend(own);
    }
    let mut structs = Vec::new();
    for path in files {
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (name, flavor, fields) in flavored_structs_in(&text) {
            structs.push(EnvStruct {
                name,
                file: file.clone(),
                flavor,
                fields,
            });
        }
    }
    Ok(structs)
}

/// The crates `frus env build` wrote, as paths relative to the project (`packages/env`), in
/// name order.
pub(crate) fn generated_packages(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(root.join("packages"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            std::fs::read_to_string(entry.path().join("Cargo.toml"))
                .is_ok_and(|text| crate::env_package::is_generated(&text))
        })
        .map(|entry| format!("packages/{}", entry.file_name().to_string_lossy()))
        .collect();
    found.sort();
    found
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
#[cfg(test)]
pub(crate) fn structs_in(text: &str) -> Vec<(String, Vec<EnvField>)> {
    flavored_structs_in(text)
        .into_iter()
        .map(|(name, _, fields)| (name, fields))
        .collect()
}

/// The `#[frus::env]` structs of one file's text: their names, their `flavor = "…"` and their
/// fields.
pub(crate) fn flavored_structs_in(text: &str) -> Vec<(String, Option<String>, Vec<EnvField>)> {
    let text = without_comments(text);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = next_env_attribute(&text, from) {
        let (args, after) = attribute_body(&text, at);
        from = after;
        if prefix_of(args) != DEFINE_PREFIX {
            continue;
        }
        let flavor = find_word(args, "flavor").and_then(|at| {
            let rest = args[at + "flavor".len()..].trim_start();
            rest.strip_prefix('=')
                .and_then(|r| first_string(r.trim_start()))
        });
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
        found.push((name, flavor, fields_in(&rest[open + 1..close])));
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
        "u64" => (0, u64::MAX.into()),
        "i8" => (i8::MIN.into(), i8::MAX.into()),
        "i16" => (i16::MIN.into(), i16::MAX.into()),
        "i32" => (i32::MIN.into(), i32::MAX.into()),
        "i64" => (i64::MIN.into(), i64::MAX.into()),
        // A pointer-sized number is 32 bits on the web and on 32-bit Android (milestone 1010):
        // a value only a 64-bit build takes fails there.
        "usize" => (0, u32::MAX.into()),
        "isize" => (i32::MIN.into(), i32::MAX.into()),
        _ => return None,
    };
    let digits = value.strip_prefix('-').unwrap_or(value);
    let fits = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && value
            .parse::<i128>()
            .is_ok_and(|n| (min..=max).contains(&n));
    (!fits).then(|| match ty {
        "usize" | "isize" => format!(
            "a whole number that fits a `{ty}` on a 32-bit target (the web, 32-bit Android)"
        ),
        _ => format!("a whole number that fits a `{ty}`"),
    })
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

/// The lines `.gitignore` gets: every `.env` file but the example, and their encrypted copies,
/// which are committed (milestone 1011).
const IGNORED: [&str; 5] = [
    ".env",
    ".env.*",
    "!.env.example",
    "!.env.encrypted",
    "!.env.*.encrypted",
];

/// Writes `.env.example` and completes `.gitignore`; what was done, said for a person.
pub(crate) fn init(root: &Path, structs: &[EnvStruct]) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    // The keys the `.env` files hold that no struct reads, and the files that could not be read.
    let read: Vec<String> = structs
        .iter()
        .flat_map(|s| s.fields.iter().map(|f| f.key.clone()))
        .collect();
    let mut loose: Vec<(String, Vec<String>)> = Vec::new();
    for name in plain_env_files(root) {
        let text = std::fs::read_to_string(root.join(&name)).unwrap_or_default();
        match crate::variant::defines_from_env(&text) {
            Ok(pairs) => {
                for (key, _) in pairs {
                    if read.contains(&key) {
                        continue;
                    }
                    match loose.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, files)) => files.push(name.clone()),
                        None => loose.push((key, vec![name.clone()])),
                    }
                }
            }
            Err(e) => said.push(format!("{name} is not read for its keys: {e}.")),
        }
    }
    let example = root.join(".env.example");
    let had = example.is_file();
    std::fs::write(&example, example_text(structs, &loose))
        .map_err(|e| format!("{}: {e}", example.display()))?;
    let keys = read.len() + loose.len();
    said.insert(
        0,
        format!(
            "{} .env.example: {}.",
            if had { "Rewrote" } else { "Wrote" },
            match keys {
                0 => "no key in a #[frus::env] struct or a .env file yet, so examples to replace"
                    .to_string(),
                1 => "1 key".to_string(),
                n => format!("{n} keys"),
            }
        ),
    );
    said.extend(ensure_ignored(root)?);
    Ok(said)
}

/// Adds to `.gitignore` the lines of [`IGNORED`] it lacks; what was done, said for a person.
pub(crate) fn ensure_ignored(root: &Path) -> Result<Vec<String>, String> {
    let gitignore = root.join(".gitignore");
    let mut text = std::fs::read_to_string(&gitignore).unwrap_or_default();
    let added = ignore_lines(&text);
    if added.is_empty() {
        return Ok(Vec::new());
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(newline);
    }
    let comment = if added.iter().all(|line| line.ends_with(".encrypted")) {
        "# The encrypted copies of the .env files are committed (frus env encrypt)."
    } else {
        "# Values for the build stay out of the repository; .env.example lists the keys, and the \
         encrypted copies are committed."
    };
    text.push_str(comment);
    text.push_str(newline);
    for line in &added {
        text.push_str(line);
        text.push_str(newline);
    }
    std::fs::write(&gitignore, text).map_err(|e| format!("{}: {e}", gitignore.display()))?;
    Ok(vec![format!(".gitignore: added {}.", added.join(", "))])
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

/// What `.env.example` says of the syntax, as the build reads it (milestone 1010).
const SYNTAX: &str = "\
# How a line reads:
#   KEY=value                  spaces around the value are dropped
#   KEY=value # a comment      a `#` after a space starts a comment
#   KEY='single $quoted'       the text as written, `#` and `$` included
#   KEY=\"double\\nquoted\"       \\n, \\\" and \\$ read, and the value may run on several lines
#   URL=${API_URL}/v2          $NAME and ${NAME} read a key given before
#   export KEY=value           `export ` is dropped, for a shell that reads the file too
";

/// `.env.example`: every key, with no value, the struct and the field's type in a comment; the
/// keys only the `.env` files hold, with the files; examples when there is no key at all.
pub(crate) fn example_text(structs: &[EnvStruct], loose: &[(String, Vec<String>)]) -> String {
    let mut text = String::from(
        "# The keys of the application, written by `frus env init`.\n\
         # Copy this file to .env (every build) or .env.<flavor> (one flavor) and fill it in;\n\
         # those files stay out of the repository. A key left commented out takes its default.\n\
         # `frus env build` writes a crate that reads every key; `frus env encrypt` writes the\n\
         # copies to commit.\n#\n",
    );
    text.push_str(SYNTAX);
    // A key is written once: a crate of every flavor (milestone 1013) reads each in every
    // flavor's struct.
    let mut written: Vec<&str> = Vec::new();
    for s in structs {
        let new: Vec<&EnvField> = s
            .fields
            .iter()
            .filter(|f| !written.contains(&f.key.as_str()))
            .collect();
        if new.is_empty() && !s.fields.is_empty() {
            continue;
        }
        written.extend(new.iter().map(|f| f.key.as_str()));
        text.push_str(&format!("\n# {} ({})\n", s.name, s.file));
        for field in new {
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
    if !loose.is_empty() {
        text.push_str("\n# In the .env files, read by no #[frus::env] struct\n");
        for (key, files) in loose {
            text.push_str(&format!("# {}\n{key}=\n", files.join(", ")));
        }
    }
    if structs.iter().all(|s| s.fields.is_empty()) && loose.is_empty() {
        text.push_str(
            "\n# Examples, to replace with the application's own keys.\n\
             # The server the application talks to.\n\
             API_URL=https://api.example.com\n\
             # A key of a service; empty here, given in .env.<flavor>.\n\
             API_KEY=\n\
             # A switch: true, false, 1 or 0 for a `bool` field.\n\
             DEBUG=false\n",
        );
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
    // The keys of the crate `frus env build` wrote, if it did (milestone 1012): one the builds
    // give that it lacks is a key the code cannot read yet.
    let packages = generated_packages(&project.root);
    let package_keys: Vec<&str> = structs
        .iter()
        .filter(|s| {
            packages
                .iter()
                .any(|p| s.file.starts_with(&format!("{p}/")))
        })
        .flat_map(|s| s.fields.iter().map(|f| f.key.as_str()))
        .collect();
    let mut stale: Vec<String> = Vec::new();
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
        // A flavor's struct reads that flavor's values, and is checked against them only.
        let fields: Vec<&EnvField> = structs
            .iter()
            .filter(|s| s.flavor.is_none() || s.flavor == *flavor)
            .flat_map(|s| &s.fields)
            .collect();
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
        if !packages.is_empty() {
            for (key, _) in given {
                if !package_keys.contains(&key.as_str()) && !stale.contains(key) {
                    stale.push(key.clone());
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
    if !stale.is_empty() {
        text.push_str(&format!(
            "note  {} not in {}: run `frus env build` to read {} from the code\n",
            stale.join(", "),
            packages.join(", "),
            if stale.len() == 1 { "it" } else { "them" }
        ));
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
        // A pointer-sized number is checked against the 32-bit targets (milestone 1010).
        assert_eq!(refusal("usize", "4294967295"), None);
        let wide = refusal("usize", "4294967296").expect("too wide for wasm32");
        assert!(wide.contains("32-bit target"), "{wide}");
        assert_eq!(refusal("isize", "-2147483648"), None);
        assert!(refusal("isize", "2147483648").is_some());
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
        assert_eq!(
            said[1],
            ".gitignore: added .env.*, !.env.example, !.env.encrypted, !.env.*.encrypted."
        );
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
        assert!(gitignore.ends_with(".env.*\n!.env.example\n!.env.encrypted\n!.env.*.encrypted\n"));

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

    /// A project with no `#[frus::env]` struct.
    fn bare_app(name: &str, manifest_extra: &str) -> (PathBuf, Project) {
        let dir = std::env::temp_dir().join(format!("frus-env-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub fn run() {}\n").unwrap();
        let manifest = format!(
            "[package]\nname = \"app\"\nversion = \"1.0.0\"\n\n[dependencies]\n\
             frus = {{ path = \"../frus\" }}\n{manifest_extra}"
        );
        std::fs::write(dir.join("Cargo.toml"), &manifest).unwrap();
        let project = Project::from_manifest(&dir, &manifest).unwrap();
        (dir, project)
    }

    #[test]
    fn init_gives_examples_and_the_files_keys() {
        // Nothing yet: examples to replace, which read as the build reads them.
        let (dir, _) = bare_app("init-examples", "");
        let said = init(&dir, &scan(&dir).unwrap()).unwrap();
        assert!(said[0].contains("so examples to replace"), "{said:?}");
        let example = std::fs::read_to_string(dir.join(".env.example")).unwrap();
        assert!(example.contains("#   KEY='single $quoted'"), "{example}");
        let given = crate::variant::defines_from_env(&example).unwrap();
        assert_eq!(
            given,
            [
                ("API_URL".to_string(), "https://api.example.com".to_string()),
                ("API_KEY".to_string(), String::new()),
                ("DEBUG".to_string(), "false".to_string()),
            ]
        );

        // Keys only the files hold are listed with them; a broken file is said, not fatal.
        std::fs::write(dir.join(".env"), "API_URL=https://a\nTOKEN=x\n").unwrap();
        std::fs::write(dir.join(".env.dev"), "TOKEN=y\nexport CDN='z'\n").unwrap();
        std::fs::write(dir.join(".env.prod"), "BROKEN\n").unwrap();
        std::fs::write(dir.join(".env.sample"), "SAMPLE=1\n").unwrap();
        let said = init(&dir, &scan(&dir).unwrap()).unwrap();
        assert_eq!(said[0], "Rewrote .env.example: 3 keys.");
        assert_eq!(
            said[1],
            ".env.prod is not read for its keys: line 1: KEY=VALUE expected."
        );
        let example = std::fs::read_to_string(dir.join(".env.example")).unwrap();
        assert!(example.ends_with(
            "\n# In the .env files, read by no #[frus::env] struct\n# .env\nAPI_URL=\n\
             # .env, .env.dev\nTOKEN=\n# .env.dev\nCDN=\n"
        ));
        assert!(!example.contains("SAMPLE"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_env_files_are_told_apart() {
        let (dir, _) = bare_app("files", "");
        for name in [
            ".env",
            ".env.dev",
            ".env.prod.encrypted",
            ".env.encrypted",
            ".env.example",
            ".env.sample",
            ".env.dev.template",
            ".env.decrypted",
            ".envrc",
            ".env.",
        ] {
            std::fs::write(dir.join(name), "A=1\n").unwrap();
        }
        assert_eq!(plain_env_files(&dir), [".env", ".env.dev"]);
        assert_eq!(
            encrypted_env_files(&dir),
            [".env.encrypted", ".env.prod.encrypted"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const PASSWORD: &str = "correct horse battery";

    #[test]
    fn encrypted_copies_are_written_and_read_back() {
        let (dir, project) = bare_app("crypto", "\n[package.metadata.frus.flavors.prod]\n");
        std::fs::write(dir.join(".env"), "API_URL=https://shared\n").unwrap();
        std::fs::write(dir.join(".env.production"), "TOKEN=\"s3cr\\\"et\"\n").unwrap();
        std::fs::write(dir.join(".env.example"), "API_URL=\n").unwrap();
        let args = CryptoArgs {
            password: Some(PASSWORD.to_string()),
            ..CryptoArgs::default()
        };
        let said = encrypt(&dir, &dir, &args).unwrap();
        assert_eq!(said[0], "Wrote .env.encrypted (from .env).");
        assert_eq!(
            said[1],
            "Wrote .env.production.encrypted (from .env.production)."
        );
        assert!(said.iter().any(|l| l.starts_with(".gitignore: added")));
        assert!(!dir.join(".env.example.encrypted").exists());
        assert!(dir.join(".env").is_file(), "the plain file stays");
        let sealed = std::fs::read_to_string(dir.join(".env.production.encrypted")).unwrap();
        assert!(sealed.starts_with("{\"version\":\"2\",\"kdf\":\"pbkdf2-hmac-sha256\""));
        assert!(!sealed.contains("s3cr"));

        // Encrypted again: the file is encrypted already.
        let again = CryptoArgs {
            files: vec![PathBuf::from(".env.encrypted")],
            ..args.clone()
        };
        assert!(encrypt(&dir, &dir, &again)
            .unwrap_err()
            .contains("encrypted already"));

        // A build reads the encrypted copy when the plain file is gone.
        std::fs::remove_file(dir.join(".env.production")).unwrap();
        crate::env_crypto::set_build_password(PASSWORD);
        let mut built = project.clone();
        let prod = Variant {
            flavor: Some("prod".into()),
            ..Variant::default()
        };
        prod.apply(Mode::Release, &mut built, &dir).unwrap();
        assert_eq!(
            built.variant.env_files,
            [".env", ".env.production.encrypted"]
        );
        assert_eq!(built.variant.env_files_aside, [".env.encrypted"]);
        assert!(built
            .variant
            .defines
            .contains(&("TOKEN".to_string(), "s3cr\"et".to_string())));

        // Decrypted: the plain file is back; one that is there needs --force.
        let refused = decrypt(&dir, &dir, &args).unwrap_err();
        assert_eq!(refused, ".env is there already: --force replaces it");
        let wrong = CryptoArgs {
            password: Some("not the password".to_string()),
            force: true,
            ..CryptoArgs::default()
        };
        let error = decrypt(&dir, &dir, &wrong).unwrap_err();
        assert!(error.contains("the password is wrong"), "{error}");
        assert!(
            !dir.join(".env.production").exists(),
            "nothing written when one file fails"
        );
        let forced = CryptoArgs {
            force: true,
            ..args.clone()
        };
        let said = decrypt(&dir, &dir, &forced).unwrap();
        assert_eq!(
            said,
            [
                "Wrote .env (from .env.encrypted).",
                "Wrote .env.production (from .env.production.encrypted)."
            ]
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(".env.production")).unwrap(),
            "TOKEN=\"s3cr\\\"et\"\n"
        );

        // One file to another name.
        let one = CryptoArgs {
            files: vec![PathBuf::from(".env.production.encrypted")],
            output: Some(PathBuf::from("copy.env")),
            ..args.clone()
        };
        decrypt(&dir, &dir, &one).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("copy.env")).unwrap(),
            "TOKEN=\"s3cr\\\"et\"\n"
        );
        let short = CryptoArgs {
            password: Some("short".to_string()),
            ..CryptoArgs::default()
        };
        assert!(encrypt(&dir, &dir, &short)
            .unwrap_err()
            .contains("at least 8 characters"));
        // A short password still opens a file: an older one may have been written with it.
        let short = CryptoArgs {
            force: true,
            ..short
        };
        let error = decrypt(&dir, &dir, &short).unwrap_err();
        assert!(error.contains("the password is wrong"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_crate_of_every_flavor_is_kept_and_checked_per_flavor() {
        use crate::env_package::{all_flavors_crates, BuildOptions, Flavors};
        let (dir, project) = bare_app(
            "package-all",
            "\n[package.metadata.frus.flavors.dev]\n\n[package.metadata.frus.flavors.prod]\n",
        );
        std::fs::write(dir.join(".env"), "API_URL=https://shared\n").unwrap();
        std::fs::write(dir.join(".env.dev"), "apiKey=dev\n").unwrap();
        std::fs::write(dir.join(".env.production"), "SENTRY=1\n").unwrap();
        let all = BuildOptions {
            flavors: Some(Flavors::All),
            ..BuildOptions::default()
        };
        let said = crate::env_package::write(&project, &dir, &all).unwrap();
        assert!(said
            .iter()
            .any(|l| l == "apiKey is not given in the flavor prod: its api_key is None there."));
        assert!(said.iter().any(|l| l.starts_with(
            "A binary holds every flavor's values: env::Flavor::Dev.env() reads one"
        )));
        assert_eq!(all_flavors_crates(&dir), ["packages/env"]);
        let tests = std::fs::read_to_string(dir.join("packages/env/tests/keys.rs")).unwrap();
        assert!(tests.contains("fn every_flavor_gives_its_values()"));

        // Written again without a word on flavors, it keeps them all; --one-flavor goes back.
        crate::env_package::write(&project, &dir, &BuildOptions::default()).unwrap();
        assert_eq!(all_flavors_crates(&dir), ["packages/env"]);

        // Each flavor's struct is checked against its own flavor, and its keys are written once
        // in .env.example.
        let structs = scan(&dir).unwrap();
        let flavors: Vec<_> = structs.iter().map(|s| s.flavor.as_deref()).collect();
        assert_eq!(flavors, [Some("dev"), Some("prod")]);
        let report = check(&project, &dir, &structs, &Variant::default()).unwrap();
        assert!(report.ok, "{}", report.text);
        let example = example_text(&structs, &[]);
        assert_eq!(example.matches("\nAPI_URL=").count(), 1, "{example}");

        crate::env_package::write(
            &project,
            &dir,
            &BuildOptions {
                flavors: Some(Flavors::One),
                ..BuildOptions::default()
            },
        )
        .unwrap();
        assert!(all_flavors_crates(&dir).is_empty());

        // --env-file writes it for the flavors of the files named, whatever their spelling.
        let only_prod = BuildOptions {
            env_files: vec![".env.production".to_string()],
            ..BuildOptions::default()
        };
        let said = crate::env_package::write(&project, &dir, &only_prod).unwrap();
        assert!(said[0].ends_with("read from prod."), "{}", said[0]);
        let lib = std::fs::read_to_string(dir.join("packages/env/src/lib.rs")).unwrap();
        assert!(lib.contains("pub enum Flavor {\n    /// `prod`.\n    Prod,\n}"));
        for (files, wanted) in [
            (".env", "every flavor reads .env"),
            (".env.qa", "declares no flavor `qa`"),
            ("config.toml", "not a .env file"),
        ] {
            let error = crate::env_package::write(
                &project,
                &dir,
                &BuildOptions {
                    env_files: vec![files.to_string()],
                    ..BuildOptions::default()
                },
            )
            .unwrap_err();
            assert!(error.contains(wanted), "{files}: {error}");
        }

        // Every flavor's values need a flavor.
        let (bare_dir, bare) = bare_app("package-all-bare", "");
        std::fs::write(bare_dir.join(".env"), "A=1\n").unwrap();
        let error = crate::env_package::write(&bare, &bare_dir, &all).unwrap_err();
        assert!(error.contains("declares no flavor"), "{error}");
        std::fs::remove_dir_all(&bare_dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What `frus env build --output-dir <name>` is asked.
    fn named(name: &str) -> crate::env_package::BuildOptions {
        crate::env_package::BuildOptions {
            name: name.to_string(),
            ..crate::env_package::BuildOptions::default()
        }
    }

    #[test]
    fn build_writes_a_crate_of_every_key() {
        let (dir, project) = bare_app(
            "package",
            "\n[package.metadata.frus.flavors.dev]\n\n[package.metadata.frus.flavors.prod]\n\n\
             [package.metadata.frus.flavors.prod.defines]\nRELEASE = \"1\"\n",
        );
        std::fs::write(dir.join(".gitignore"), "/target\n").unwrap();
        // No key: nothing to build.
        let (empty, bare) = bare_app("package-empty", "");
        let error = crate::env_package::write(&bare, &empty, &named(PACKAGE)).unwrap_err();
        assert!(error.starts_with("no key to build from"), "{error}");
        assert!(!empty.join("packages").exists());
        std::fs::remove_dir_all(&empty).unwrap();

        std::fs::write(dir.join(".env"), "API_URL=https://shared\n").unwrap();
        std::fs::write(dir.join(".env.development"), "apiKey=dev\n").unwrap();
        std::fs::write(dir.join(".env.staging"), "X=1\n").unwrap();
        let said = crate::env_package::write(&project, &dir, &named(PACKAGE)).unwrap();
        assert_eq!(
            said[0],
            "Wrote packages/env: 3 keys (1 in every build, 2 not), read from dev, prod."
        );
        // Milestone 1013: each key a build lacks is told, and what the binary holds.
        assert_eq!(
            said[1..4],
            [
                "apiKey is not given in the build of prod: env::get().api_key is None there.",
                "RELEASE is not given in the build of dev: env::get().release is None there.",
                "A binary holds the values of its own flavor only (--all-flavors holds every \
                 flavor's).",
            ]
        );
        assert_eq!(
            said[4],
            "Cargo.toml: added `env = { path = \"packages/env\" }` to [dependencies]."
        );
        assert!(said.contains(
            &".env.staging is read by no build: Cargo.toml declares no flavor `staging` \
              ([package.metadata.frus.flavors.staging])."
                .to_string()
        ));
        assert!(said.iter().any(|l| l.starts_with(".gitignore: added")));
        let manifest = std::fs::read_to_string(dir.join("packages/env/Cargo.toml")).unwrap();
        assert!(manifest.contains("name = \"env\"\nversion = \"1.0.0\"\n"));
        assert!(manifest.contains(
            "[dependencies]\nfrus = { path = \"../../../frus\", default-features = false }\n"
        ));
        let lib = std::fs::read_to_string(dir.join("packages/env/src/lib.rs")).unwrap();
        assert!(lib.contains("    pub api_url: &'static str,\n"));
        assert!(lib.contains("    pub api_key: Option<&'static str>,\n"));
        assert!(lib.contains("    pub release: Option<&'static str>,\n"));
        assert!(!lib.contains("https://shared"), "no value in the crate");
        let app = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(app.contains("frus = { path = \"../frus\" }\nenv = { path = \"packages/env\" }\n"));

        // The crate is the application's part: the project found from inside it is the
        // application, and `frus env` reads its struct.
        let found = Project::find(&dir.join("packages/env/src")).unwrap();
        assert_eq!(found.root, dir);
        let structs = scan(&dir).unwrap();
        assert_eq!(structs.len(), 1);
        assert_eq!(structs[0].file, "packages/env/src/lib.rs");

        // Again: written again, the dependency not added twice.
        let said = crate::env_package::write(&project, &dir, &named(PACKAGE)).unwrap();
        assert!(!said.iter().any(|l| l.starts_with("Cargo.toml: added")));

        // A key the files gain is one the crate does not read yet: check says so.
        std::fs::write(dir.join(".env"), "API_URL=https://shared\nNEW_KEY=1\n").unwrap();
        let report = check(&project, &dir, &scan(&dir).unwrap(), &Variant::default()).unwrap();
        assert!(report.ok, "{}", report.text);
        assert!(
            report.text.ends_with(
                "note  NEW_KEY not in packages/env: run `frus env build` to read it from the \
                 code\n"
            ),
            "{}",
            report.text
        );

        // A folder of the user's own is never written over, nor the application's name taken.
        std::fs::create_dir_all(dir.join("packages/mine")).unwrap();
        std::fs::write(
            dir.join("packages/mine/Cargo.toml"),
            "[package]\nname = \"mine\"\n",
        )
        .unwrap();
        let error = crate::env_package::write(&project, &dir, &named("mine")).unwrap_err();
        assert!(error.contains("did not write it"), "{error}");
        let error = crate::env_package::write(&project, &dir, &named("app")).unwrap_err();
        assert!(error.contains("the application's own name"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
