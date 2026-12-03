// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Query parameters and form fields: [`Parameters`], [`ParamValue`], [`ListFormat`], and
//! how they are written into an address or a form body.

/// How a parameter with **several values** is written.
///
/// With `ids = [1, 2]`:
///
/// | format | written as |
/// |---|---|
/// | [`Multi`](ListFormat::Multi) (the default) | `ids=1&ids=2` |
/// | [`MultiCompatible`](ListFormat::MultiCompatible) | `ids[]=1&ids[]=2` |
/// | [`Csv`](ListFormat::Csv) | `ids=1,2` |
/// | [`Ssv`](ListFormat::Ssv) | `ids=1%202` (space separated) |
/// | [`Tsv`](ListFormat::Tsv) | `ids=1%092` (tab separated) |
/// | [`Pipes`](ListFormat::Pipes) | `ids=1%7C2` in an address, `ids=1\|2` in a form body |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ListFormat {
    /// Comma separated: `ids=1,2`.
    Csv,
    /// Space separated: `ids=1%202`.
    Ssv,
    /// Tab separated: `ids=1%092`.
    Tsv,
    /// Pipe separated: `ids=1|2` (`ids=1%7C2` once in an address).
    Pipes,
    /// The name repeated, once per value: `ids=1&ids=2`. The default.
    #[default]
    Multi,
    /// The name repeated with brackets, once per value: `ids[]=1&ids[]=2`, what some
    /// server frameworks expect for a list.
    MultiCompatible,
}

/// One value of a [`Parameters`] map: nothing, a single value, several, or a **nested map**.
///
/// A nested map is written with brackets, deeply: `{"a": {"b": "c"}}` becomes `a[b]=c`
/// (`a%5Bb%5D=c` in a form body). Nesting may go to any depth, and a list may hold maps.
///
/// ```
/// use frus_shell::dio::{ListFormat, Parameters};
///
/// let params = Parameters::new().with(
///     "filter",
///     Parameters::new().with("city", "Paris").with("age", vec!["18", "30"]),
/// );
/// assert_eq!(
///     params.to_query_string(ListFormat::Multi),
///     "filter[city]=Paris&filter[age]=18&filter[age]=30"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParamValue {
    /// No value: the name is written alone (`?debug`).
    Null,
    /// One value.
    Text(String),
    /// Several values, written as the [`ListFormat`] says.
    List(Vec<String>),
    /// A nested map, written with brackets: `a[b]=c`.
    Map(Parameters),
}

impl From<&str> for ParamValue {
    fn from(v: &str) -> Self {
        ParamValue::Text(v.to_string())
    }
}

impl From<String> for ParamValue {
    fn from(v: String) -> Self {
        ParamValue::Text(v)
    }
}

impl From<&String> for ParamValue {
    fn from(v: &String) -> Self {
        ParamValue::Text(v.clone())
    }
}

macro_rules! param_from_display {
    ($($t:ty),*) => {$(
        impl From<$t> for ParamValue {
            fn from(v: $t) -> Self {
                ParamValue::Text(v.to_string())
            }
        }
    )*};
}
param_from_display!(
    bool, char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

impl<T: Into<String>> From<Vec<T>> for ParamValue {
    fn from(v: Vec<T>) -> Self {
        ParamValue::List(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<ParamValue>> From<Option<T>> for ParamValue {
    /// `None` is [`ParamValue::Null`].
    fn from(v: Option<T>) -> Self {
        v.map_or(ParamValue::Null, Into::into)
    }
}

impl From<Parameters> for ParamValue {
    /// A nested map of parameters, written with brackets (`a[b]=c`).
    fn from(v: Parameters) -> Self {
        ParamValue::Map(v)
    }
}

/// An ordered map from a name to a [`ParamValue`]: query parameters, or the fields of a
/// form.
///
/// Names are case-sensitive. Inserting a name that is already there replaces its value
/// in place, so the order is that of first insertion.
///
/// ```
/// use frus_shell::dio::Parameters;
///
/// let params = Parameters::new()
///     .with("q", "rust ui")
///     .with("page", 2)
///     .with("tags", vec!["a", "b"]);
/// assert_eq!(params.len(), 3);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parameters {
    entries: Vec<(String, ParamValue)>,
}

impl Parameters {
    /// No parameter.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `name` to `value`, returning the value it replaces.
    pub fn insert(
        &mut self,
        name: impl Into<String>,
        value: impl Into<ParamValue>,
    ) -> Option<ParamValue> {
        let name = name.into();
        let value = value.into();
        match self.entries.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => Some(std::mem::replace(old, value)),
            None => {
                self.entries.push((name, value));
                None
            }
        }
    }

    /// [`insert`](Self::insert), chained.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<ParamValue>) -> Self {
        self.insert(name, value);
        self
    }

    /// The value of `name`.
    pub fn get(&self, name: &str) -> Option<&ParamValue> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// Whether `name` is present.
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Removes `name`, returning its value.
    pub fn remove(&mut self, name: &str) -> Option<ParamValue> {
        let i = self.entries.iter().position(|(n, _)| n == name)?;
        Some(self.entries.remove(i).1)
    }

    /// Removes every parameter.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// How many parameters there are.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is no parameter.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every parameter, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ParamValue)> {
        self.entries.iter().map(|(n, v)| (n.as_str(), v))
    }

    /// Inserts every parameter of `other`, its values winning over these.
    pub fn add_all(&mut self, other: &Parameters) {
        for (name, value) in other.iter() {
            self.insert(name, value.clone());
        }
    }

    /// Written as an address's query string, `a=1&b=2`, without the `?`.
    pub fn to_query_string(&self, format: ListFormat) -> String {
        encode(&self.node(), format, true)
    }

    /// Written as an `application/x-www-form-urlencoded` body.
    pub fn to_form_string(&self, format: ListFormat) -> String {
        encode(&self.node(), format, false)
    }

    fn node(&self) -> Node {
        Node::Map(
            self.entries
                .iter()
                .map(|(name, value)| (name.clone(), value.node()))
                .collect(),
        )
    }

    /// The parameters as a JSON object, with string values: what a form becomes when the
    /// request says its body is JSON. A nested map becomes a nested object.
    pub(crate) fn to_json_string(&self) -> String {
        let mut out = String::new();
        json_object(&mut out, self);
        out
    }
}

/// One [`ParamValue`] written as JSON.
fn json_param_value(out: &mut String, value: &ParamValue) {
    match value {
        ParamValue::Null => out.push_str("null"),
        ParamValue::Text(t) => json_string(out, t),
        ParamValue::List(l) => {
            out.push('[');
            for (j, v) in l.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                json_string(out, v);
            }
            out.push(']');
        }
        ParamValue::Map(p) => json_object(out, p),
    }
}

/// A [`Parameters`] map written as a JSON object.
fn json_object(out: &mut String, params: &Parameters) {
    out.push('{');
    for (i, (name, value)) in params.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        json_string(out, name);
        out.push(':');
        json_param_value(out, value);
    }
    out.push('}');
}

impl ParamValue {
    /// The [`Node`] this value is written from.
    fn node(&self) -> Node {
        match self {
            ParamValue::Null => Node::Null,
            ParamValue::Text(t) => Node::Scalar(t.clone()),
            ParamValue::List(l) => Node::List(l.iter().cloned().map(Node::Scalar).collect()),
            ParamValue::Map(p) => p.node(),
        }
    }
}

impl<K: Into<String>, V: Into<ParamValue>> FromIterator<(K, V)> for Parameters {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut params = Parameters::new();
        params.extend(iter);
        params
    }
}

impl<K: Into<String>, V: Into<ParamValue>> Extend<(K, V)> for Parameters {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (name, value) in iter {
            self.insert(name, value);
        }
    }
}

impl<K: Into<String>, V: Into<ParamValue>, const N: usize> From<[(K, V); N]> for Parameters {
    fn from(pairs: [(K, V); N]) -> Self {
        pairs.into_iter().collect()
    }
}

/// A JSON string literal, escaped.
fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The tree a parameter map, or a JSON value, is written from: nested maps become
/// `a[b]=…`, lists follow the [`ListFormat`].
pub(crate) enum Node {
    Null,
    Scalar(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

#[cfg(feature = "json")]
impl Node {
    /// A JSON value's tree: strings as they are, numbers and booleans spelled out.
    pub(crate) fn from_json(value: &serde_json::Value) -> Node {
        use serde_json::Value;
        match value {
            Value::Null => Node::Null,
            Value::Bool(b) => Node::Scalar(b.to_string()),
            Value::Number(n) => Node::Scalar(n.to_string()),
            Value::String(s) => Node::Scalar(s.clone()),
            Value::Array(a) => Node::List(a.iter().map(Node::from_json).collect()),
            Value::Object(o) => Node::Map(
                o.iter()
                    .map(|(k, v)| (k.clone(), Node::from_json(v)))
                    .collect(),
            ),
        }
    }
}

/// Percent-encodes `s` as a query component: the unreserved characters stay, a space
/// becomes `+`, everything else `%XX` (UTF-8).
pub(crate) fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn separator(format: ListFormat) -> &'static str {
    match format {
        ListFormat::Csv => ",",
        ListFormat::Ssv => "%20",
        ListFormat::Tsv => "%09",
        ListFormat::Pipes => "|",
        ListFormat::Multi | ListFormat::MultiCompatible => "&",
    }
}

/// Writes `node` as `name=value` pairs joined by `&`. `query` keeps the brackets of nested
/// names readable (`a[b]`), a form body encodes them (`a%5Bb%5D`).
pub(crate) fn encode(node: &Node, format: ListFormat, query: bool) -> String {
    let (left, right) = if query { ("[", "]") } else { ("%5B", "%5D") };
    let mut pairs: Vec<String> = Vec::new();
    fn walk(
        node: &Node,
        path: &str,
        format: ListFormat,
        brackets: (&str, &str),
        pairs: &mut Vec<String>,
    ) {
        let (left, right) = brackets;
        match node {
            Node::Null => {
                if !path.is_empty() {
                    pairs.push(path.to_string());
                }
            }
            Node::Scalar(s) => pairs.push(format!("{path}={}", encode_component(s))),
            Node::List(items) => match format {
                ListFormat::Multi | ListFormat::MultiCompatible => {
                    for (i, item) in items.iter().enumerate() {
                        let nested = matches!(item, Node::List(_) | Node::Map(_));
                        let sub = match (format, nested) {
                            (ListFormat::Multi, false) => path.to_string(),
                            (ListFormat::Multi, true) => format!("{path}{left}{i}{right}"),
                            (_, false) => format!("{path}{left}{right}"),
                            (_, true) => format!("{path}{left}{i}{right}"),
                        };
                        walk(item, &sub, format, brackets, pairs);
                    }
                }
                _ => {
                    let joined: Vec<String> = items
                        .iter()
                        .map(|item| match item {
                            Node::Scalar(s) => encode_component(s),
                            _ => String::new(),
                        })
                        .collect();
                    pairs.push(format!("{path}={}", joined.join(separator(format))));
                }
            },
            Node::Map(entries) => {
                for (key, value) in entries {
                    let key = encode_component(key);
                    let sub = if path.is_empty() {
                        key
                    } else {
                        format!("{path}{left}{key}{right}")
                    };
                    walk(value, &sub, format, brackets, pairs);
                }
            }
        }
    }
    walk(node, "", format, (left, right), &mut pairs);
    pairs.join("&")
}

/// An address split as RFC 3986 (appendix B) does.
#[derive(Debug, Default, PartialEq, Eq)]
struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

/// Whether `s` starts with a scheme (`http:`, `mailto:`, `x-y+z:`): a letter, then letters,
/// digits, `+`, `-` or `.`, then `:`.
fn scheme_of(s: &str) -> Option<&str> {
    let colon = s.find(':')?;
    let scheme = &s[..colon];
    let mut bytes = scheme.bytes();
    let first = bytes.next()?;
    (first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))
    .then_some(scheme)
}

fn split(url: &str) -> Parts<'_> {
    let mut rest = url;
    let mut parts = Parts::default();
    if let Some(scheme) = scheme_of(rest) {
        parts.scheme = Some(scheme);
        rest = &rest[scheme.len() + 1..];
    }
    if let Some((before, fragment)) = rest.split_once('#') {
        parts.fragment = Some(fragment);
        rest = before;
    }
    if let Some((before, query)) = rest.split_once('?') {
        parts.query = Some(query);
        rest = before;
    }
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find('/').unwrap_or(after.len());
        parts.authority = Some(&after[..end]);
        rest = &after[end..];
    }
    parts.path = rest;
    parts
}

fn recompose(
    scheme: Option<&str>,
    authority: Option<&str>,
    path: &str,
    query: Option<&str>,
    fragment: Option<&str>,
) -> String {
    let mut out = String::new();
    if let Some(s) = scheme {
        out.push_str(s);
        out.push(':');
    }
    if let Some(a) = authority {
        out.push_str("//");
        out.push_str(a);
    }
    out.push_str(path);
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Removes the `.` and `..` segments of a path (RFC 3986, section 5.2.4).
fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut output: Vec<&str> = Vec::new();
    // Each output entry is a segment with its leading `/` (or none for the first one of a
    // relative path).
    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../") {
            input = rest;
        } else if let Some(rest) = input.strip_prefix("./") {
            input = rest;
        } else if input.starts_with("/./") {
            input = &input[2..];
        } else if input == "/." {
            input = "/";
        } else if input.starts_with("/../") {
            input = &input[3..];
            output.pop();
        } else if input == "/.." {
            input = "/";
            output.pop();
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let start = usize::from(input.starts_with('/'));
            let end = input[start..].find('/').map_or(input.len(), |i| i + start);
            output.push(&input[..end]);
            input = &input[end..];
        }
    }
    output.concat()
}

/// Percent-encodes the bytes of `s` that may not appear as they are, keeping the escapes
/// already there (`%20`) and the characters `allowed` says may stay.
fn encode_invalid(s: &str, allowed: fn(u8) -> bool) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let escape = b == b'%'
            && i + 2 < bytes.len()
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit();
        if escape || (b != b'%' && allowed(b)) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        i += 1;
    }
    out
}

/// The characters a path may hold as they are: the unreserved ones, the sub-delimiters,
/// `:`, `@` and `/`.
fn path_char(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'-' | b'.'
                | b'_'
                | b'~'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
                | b':'
                | b'@'
                | b'/'
        )
}

/// A query's characters: a path's, `?`, and the brackets of `a[]=1`.
fn query_char(b: u8) -> bool {
    path_char(b) || matches!(b, b'?' | b'[' | b']')
}

/// An address made valid the way a lenient parser would: the characters a path or a
/// query may not hold as they are (a space, `"`, a non-ASCII letter…) percent-encoded,
/// the escapes already there kept, and the dot segments removed.
fn normalize(url: &str) -> String {
    let p = split(url);
    let path = remove_dot_segments(&encode_invalid(p.path, path_char));
    let query = p.query.map(|q| encode_invalid(q, query_char));
    let fragment = p.fragment.map(|f| encode_invalid(f, query_char));
    recompose(
        p.scheme,
        p.authority,
        &path,
        query.as_deref(),
        fragment.as_deref(),
    )
}

/// Joins `base_url` and `path` the way the client does, adds `query`, and normalises the
/// result (see `normalize`).
///
/// A `path` that starts with `http:` or `https:` is used as it is. Otherwise the two are
/// **concatenated** (so `https://api.example.com/v1/` and `users` give
/// `https://api.example.com/v1/users`, and a base without its final `/` gives
/// `…/v1users`), and a doubled `/` after the scheme is made single.
pub(crate) fn compose_url(base_url: &str, path: &str, query: &str) -> String {
    let mut url = if path.starts_with("http:") || path.starts_with("https:") {
        path.to_string()
    } else {
        let joined = format!("{base_url}{path}");
        if joined.matches(":/").count() == 1 {
            let (scheme, rest) = joined.split_once(":/").unwrap_or((&joined, ""));
            format!("{scheme}:/{}", rest.replace("//", "/"))
        } else {
            joined
        }
    };
    if !query.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(query);
    }
    normalize(&url)
}

/// Resolves a redirect's `Location` against the address that answered with it (RFC 3986,
/// section 5.2.2), dropping the fragment.
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn resolve_location(current: &str, location: &str) -> String {
    let base = split(current);
    let r = split(location.trim());
    let (scheme, authority, path, query): (Option<&str>, Option<&str>, String, Option<&str>) =
        if r.scheme.is_some() {
            (r.scheme, r.authority, remove_dot_segments(r.path), r.query)
        } else if r.authority.is_some() {
            (
                base.scheme,
                r.authority,
                remove_dot_segments(r.path),
                r.query,
            )
        } else if r.path.is_empty() {
            (
                base.scheme,
                base.authority,
                base.path.to_string(),
                r.query.or(base.query),
            )
        } else if r.path.starts_with('/') {
            (
                base.scheme,
                base.authority,
                remove_dot_segments(r.path),
                r.query,
            )
        } else {
            let merged = if base.authority.is_some() && base.path.is_empty() {
                format!("/{}", r.path)
            } else {
                let dir = &base.path[..base.path.rfind('/').map_or(0, |i| i + 1)];
                format!("{dir}{}", r.path)
            };
            (
                base.scheme,
                base.authority,
                remove_dot_segments(&merged),
                r.query,
            )
        };
    normalize(&recompose(scheme, authority, &path, query, None))
}

/// The origin of an address: its scheme, host and port (the scheme's default port when
/// none is written), lower-cased. `None` for an address without a host.
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn origin(url: &str) -> Option<(String, String, u16)> {
    let p = split(url);
    let scheme = p.scheme?.to_ascii_lowercase();
    let authority = p.authority?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        (host, after.strip_prefix(':'))
    } else {
        match host_port.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (host_port, None),
        }
    };
    let default = match scheme.as_str() {
        "https" | "wss" => 443,
        _ => 80,
    };
    let port = match port {
        Some(p) if !p.is_empty() => p.parse().ok()?,
        _ => default,
    };
    Some((scheme, host.to_ascii_lowercase(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_strings_and_list_formats() {
        let p = Parameters::new()
            .with("q", "a b&c")
            .with("ids", vec!["1", "2"])
            .with("flag", ParamValue::Null);
        assert_eq!(
            p.to_query_string(ListFormat::Multi),
            "q=a+b%26c&ids=1&ids=2&flag"
        );
        assert_eq!(
            p.to_query_string(ListFormat::MultiCompatible),
            "q=a+b%26c&ids[]=1&ids[]=2&flag"
        );
        assert_eq!(p.to_query_string(ListFormat::Csv), "q=a+b%26c&ids=1,2&flag");
        assert_eq!(
            p.to_query_string(ListFormat::Pipes),
            "q=a+b%26c&ids=1|2&flag"
        );
        assert_eq!(
            p.to_query_string(ListFormat::Ssv),
            "q=a+b%26c&ids=1%202&flag"
        );
        assert_eq!(
            p.to_query_string(ListFormat::Tsv),
            "q=a+b%26c&ids=1%092&flag"
        );
        assert_eq!(
            p.to_form_string(ListFormat::MultiCompatible),
            "q=a+b%26c&ids%5B%5D=1&ids%5B%5D=2&flag"
        );
    }

    #[test]
    fn nested_maps_are_written_with_brackets() {
        let p = Parameters::new()
            .with("q", "rust")
            .with(
                "filter",
                Parameters::new()
                    .with("city", "Z\u{00fc}rich")
                    .with("tags", vec!["a", "b"]),
            )
            .with(
                "page",
                Parameters::new().with("deep", Parameters::new().with("n", 2)),
            );
        // In an address the brackets stay readable; a list follows the ListFormat.
        assert_eq!(
            p.to_query_string(ListFormat::Multi),
            "q=rust&filter[city]=Z%C3%BCrich&filter[tags]=a&filter[tags]=b&page[deep][n]=2"
        );
        assert_eq!(
            p.to_query_string(ListFormat::Csv),
            "q=rust&filter[city]=Z%C3%BCrich&filter[tags]=a,b&page[deep][n]=2"
        );
        // In a form body the brackets are percent-encoded.
        assert_eq!(
            Parameters::new()
                .with("a", Parameters::new().with("b", "c"))
                .to_form_string(ListFormat::Multi),
            "a%5Bb%5D=c"
        );
        // As JSON (a form sent under a JSON content type) the nesting is objects.
        assert_eq!(
            Parameters::new()
                .with(
                    "a",
                    Parameters::new().with("b", "c").with("d", vec!["1", "2"])
                )
                .to_json_string(),
            r#"{"a":{"b":"c","d":["1","2"]}}"#
        );
    }

    #[test]
    fn insert_replaces_in_place() {
        let mut p: Parameters = [("a", 1), ("b", 2)].into();
        assert_eq!(p.insert("a", 3), Some(ParamValue::Text("1".into())));
        assert_eq!(p.to_query_string(ListFormat::Multi), "a=3&b=2");
        p.add_all(&[("c", "x"), ("b", "y")].into());
        assert_eq!(p.to_query_string(ListFormat::Multi), "a=3&b=y&c=x");
        assert_eq!(p.remove("a"), Some(ParamValue::Text("3".into())));
        assert_eq!(p.to_json_string(), r#"{"b":"y","c":"x"}"#);
    }

    #[test]
    fn urls_join_like_the_client() {
        assert_eq!(
            compose_url("https://a.com/v1/", "users", ""),
            "https://a.com/v1/users"
        );
        assert_eq!(
            compose_url("https://a.com/v1", "users", ""),
            "https://a.com/v1users"
        );
        assert_eq!(
            compose_url("https://a.com/v1/", "/users", "x=1"),
            "https://a.com/v1/users?x=1"
        );
        assert_eq!(
            compose_url("https://a.com/", "http://b.org/p?y=2", "x=1"),
            "http://b.org/p?y=2&x=1"
        );
        assert_eq!(
            compose_url("https://a.com/v1/", "../v2/./items", ""),
            "https://a.com/v2/items"
        );
        assert_eq!(compose_url("", "", ""), "");
    }

    #[test]
    fn locations_resolve_against_the_current_address() {
        let cur = "http://h:1/a/b?q=1";
        assert_eq!(resolve_location(cur, "/c"), "http://h:1/c");
        assert_eq!(resolve_location(cur, "c"), "http://h:1/a/c");
        assert_eq!(resolve_location(cur, "../c"), "http://h:1/c");
        assert_eq!(resolve_location(cur, "//other/x"), "http://other/x");
        assert_eq!(resolve_location(cur, "https://z/"), "https://z/");
        assert_eq!(resolve_location(cur, "?r=2"), "http://h:1/a/b?r=2");
        // An absolute address inside the query does not make the reference absolute.
        assert_eq!(
            resolve_location(cur, "/login?next=https://app.example/x"),
            "http://h:1/login?next=https://app.example/x"
        );
        assert_eq!(
            resolve_location("http://h/a/b/c", "../../d?x=1#frag"),
            "http://h/d?x=1"
        );
        assert_eq!(resolve_location(cur, ""), "http://h:1/a/b?q=1");
        assert_eq!(resolve_location(cur, "HTTPS://Z/p"), "HTTPS://Z/p");
        assert_eq!(resolve_location("http://h", "x"), "http://h/x");
        assert_eq!(resolve_location(cur, "/a b"), "http://h:1/a%20b");
    }

    #[test]
    fn paths_are_percent_encoded_like_a_lenient_parser() {
        assert_eq!(
            compose_url("https://a.com/", "search/hello world", ""),
            "https://a.com/search/hello%20world"
        );
        assert_eq!(
            compose_url("https://a.com/", "users/Zoë", ""),
            "https://a.com/users/Zo%C3%AB"
        );
        assert_eq!(
            compose_url("https://a.com/", "already%20done/100%", ""),
            "https://a.com/already%20done/100%25"
        );
        assert_eq!(
            compose_url("https://a.com/", "s?q=a b&t=\"x\"", "page=2"),
            "https://a.com/s?q=a%20b&t=%22x%22&page=2"
        );
        assert_eq!(
            compose_url("https://a.com/", "keep/(this);v=1:@x", "ids[]=1"),
            "https://a.com/keep/(this);v=1:@x?ids[]=1"
        );
        assert_eq!(
            compose_url("https://a.com/", "x", "ids=1|2"),
            "https://a.com/x?ids=1%7C2"
        );
    }

    #[test]
    fn origins() {
        assert_eq!(
            origin("http://A.com/x"),
            Some(("http".into(), "a.com".into(), 80))
        );
        assert_eq!(
            origin("https://u:p@a.com:8443/"),
            Some(("https".into(), "a.com".into(), 8443))
        );
        assert_eq!(
            origin("http://[::1]:9/"),
            Some(("http".into(), "::1".into(), 9))
        );
        assert_eq!(origin("/relative"), None);
        assert_ne!(origin("http://127.0.0.1:1/"), origin("http://localhost:1/"));
    }
}
