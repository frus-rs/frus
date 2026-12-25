// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! How a `.env` file reads (milestones 965, 1010), and which file a flavor reads.
//!
//! This file is the same, byte for byte, in `frus-cli` (which reads the files for `frus run`,
//! `frus build` and `frus env`) and in `frus-macros` (where `#[frus::env]` reads them itself
//! when cargo builds without frus, milestone 1013): a test of `frus-cli` compares the two, so
//! a file never reads one way in one build and another way in the other.

#![allow(dead_code)]

/// The spellings of the flavors almost every application has: a flavor's file can have any
/// name of its group (milestones 965, 1010).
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

/// The defines of a `.env` file on its own: see [`defines_from_env_after`].
pub(crate) fn defines_from_env(text: &str) -> Result<Vec<(String, String)>, String> {
    defines_from_env_after(text, &[])
}

/// The defines of a `.env` file (milestones 965, 1010), read with the rules of the dotenv files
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
