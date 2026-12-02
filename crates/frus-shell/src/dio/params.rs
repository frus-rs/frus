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
/// | [`Pipes`](ListFormat::Pipes) | `ids=1\|2` |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum ListFormat {
    /// Comma separated: `ids=1,2`.
    Csv,
    /// Space separated: `ids=1%202`.
    Ssv,
    /// Tab separated: `ids=1%092`.
    Tsv,
    /// Pipe separated: `ids=1|2`.
    Pipes,
    /// The name repeated, once per value: `ids=1&ids=2`. The default.
    #[default]
    Multi,
    /// The name repeated with brackets, once per value: `ids[]=1&ids[]=2`, what some
    /// server frameworks expect for a list.
    MultiCompatible,
}

/// One value of a [`Parameters`] map: nothing, a single value, or several.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParamValue {
    /// No value: the name is written alone (`?debug`).
    Null,
    /// One value.
    Text(String),
    /// Several values, written as the [`ListFormat`] says.
    List(Vec<String>),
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
                .map(|(name, value)| {
                    let node = match value {
                        ParamValue::Null => Node::Null,
                        ParamValue::Text(t) => Node::Scalar(t.clone()),
                        ParamValue::List(l) => {
                            Node::List(l.iter().cloned().map(Node::Scalar).collect())
                        }
                    };
                    (name.clone(), node)
                })
                .collect(),
        )
    }

    /// The parameters as a JSON object, with string values: what a form becomes when the
    /// request says its body is JSON.
    pub(crate) fn to_json_string(&self) -> String {
        let mut out = String::from("{");
        for (i, (name, value)) in self.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            json_string(&mut out, name);
            out.push(':');
            match value {
                ParamValue::Null => out.push_str("null"),
                ParamValue::Text(t) => json_string(&mut out, t),
                ParamValue::List(l) => {
                    out.push('[');
                    for (j, v) in l.iter().enumerate() {
                        if j > 0 {
                            out.push(',');
                        }
                        json_string(&mut out, v);
                    }
                    out.push(']');
                }
            }
        }
        out.push('}');
        out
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

/// Joins `base_url` and `path` the way the client does, adds `query`, and removes the
/// `.` and `..` segments of the path.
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
    normalize_path(&url)
}

/// Removes the dot segments of an address's path (RFC 3986, section 5.2.4).
fn normalize_path(url: &str) -> String {
    // Where the path starts: after `scheme://authority`, or at the start.
    let path_start = match url.find("://") {
        Some(i) => url[i + 3..]
            .find(['/', '?', '#'])
            .map_or(url.len(), |j| i + 3 + j),
        None => 0,
    };
    let path_end = url[path_start..]
        .find(['?', '#'])
        .map_or(url.len(), |j| path_start + j);
    let path = &url[path_start..path_end];
    if !path.split('/').any(|s| s == "." || s == "..") {
        return url.to_string();
    }
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').collect();
    let last = segments.len() - 1;
    for (i, seg) in segments.iter().enumerate() {
        match *seg {
            "." => {
                if i == last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if i == last {
                    out.push("");
                }
            }
            s => out.push(s),
        }
    }
    format!(
        "{}{}{}",
        &url[..path_start],
        out.join("/"),
        &url[path_end..]
    )
}

/// Resolves a redirect's `Location` against the address that answered with it.
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn resolve_location(current: &str, location: &str) -> String {
    let location = location.trim();
    if location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = current.split_once("://").unwrap_or(("http", current));
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = format!("{scheme}://{}", &rest[..authority_end]);
    if let Some(stripped) = location.strip_prefix("//") {
        return format!("{scheme}://{stripped}");
    }
    if location.starts_with('/') {
        return normalize_path(&format!("{origin}{location}"));
    }
    let path = &rest[authority_end..];
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    if location.starts_with('?') {
        return format!("{origin}{path}{location}");
    }
    let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    let dir = if dir.is_empty() { "/" } else { dir };
    normalize_path(&format!("{origin}{dir}{location}"))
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
    }
}
