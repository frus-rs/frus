// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Headers`]: a case-insensitive map from a header's name to its values.

use std::collections::BTreeMap;
use std::fmt;

/// HTTP headers: a **case-insensitive** map from a name to **one or more** values.
///
/// `Content-Type`, `content-type` and `CONTENT-TYPE` are the same header. A name keeps the
/// spelling it was first given, and the order of insertion is kept, so a request goes out
/// with its headers in the order they were set.
///
/// ```
/// use frus_shell::dio::Headers;
///
/// let mut headers = Headers::new();
/// headers.set("Content-Type", Headers::JSON_CONTENT_TYPE);
/// headers.add("Accept", "text/plain");
/// headers.add("accept", "application/json");
///
/// assert_eq!(headers.value("content-type"), Some("application/json"));
/// assert_eq!(headers.get("ACCEPT").map(<[String]>::len), Some(2));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Headers {
    entries: Vec<(String, Vec<String>)>,
}

impl Headers {
    /// `accept`.
    pub const ACCEPT_HEADER: &'static str = "accept";
    /// `content-encoding`.
    pub const CONTENT_ENCODING_HEADER: &'static str = "content-encoding";
    /// `content-length`.
    pub const CONTENT_LENGTH_HEADER: &'static str = "content-length";
    /// `content-type`.
    pub const CONTENT_TYPE_HEADER: &'static str = "content-type";
    /// `www-authenticate`.
    pub const WWW_AUTHENTICATE_HEADER: &'static str = "www-authenticate";

    /// `application/json`: the content type of a JSON body.
    pub const JSON_CONTENT_TYPE: &'static str = "application/json";
    /// `application/x-www-form-urlencoded`: the content type of an HTML form's fields,
    /// `name=value&other=value`.
    pub const FORM_URL_ENCODED_CONTENT_TYPE: &'static str = "application/x-www-form-urlencoded";
    /// `text/plain`.
    pub const TEXT_PLAIN_CONTENT_TYPE: &'static str = "text/plain";
    /// `multipart/form-data`: fields and files in one body.
    pub const MULTIPART_FORM_DATA_CONTENT_TYPE: &'static str = "multipart/form-data";

    /// No header at all.
    pub fn new() -> Self {
        Self::default()
    }

    fn position(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.entries
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    /// Every value of the header `name`, whatever its case; `None` when it is absent.
    pub fn get(&self, name: &str) -> Option<&[String]> {
        self.position(name).map(|i| self.entries[i].1.as_slice())
    }

    /// The value of the header `name`, whatever its case.
    ///
    /// For a header sent more than once this is the **first** value; [`get`](Self::get)
    /// returns them all.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.get(name)
            .and_then(|values| values.first())
            .map(String::as_str)
    }

    /// Whether the header `name` is present, whatever its case.
    pub fn contains(&self, name: &str) -> bool {
        self.position(name).is_some()
    }

    /// Adds `value` to the header `name`, after the values it already has.
    pub fn add(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        match self.position(&name) {
            Some(i) => self.entries[i].1.push(value),
            None => self
                .entries
                .push((name.trim().to_string(), vec![value.trim().to_string()])),
        }
    }

    /// Sets the header `name` to `value` alone, replacing whatever values it had.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.set_all(name, vec![value.into().trim().to_string()]);
    }

    /// Sets the header `name` to `values`, replacing whatever values it had. An empty list
    /// removes the header.
    pub fn set_all(&mut self, name: impl Into<String>, values: Vec<String>) {
        let name = name.into();
        if values.is_empty() {
            self.remove_all(&name);
            return;
        }
        match self.position(&name) {
            Some(i) => self.entries[i].1 = values,
            None => self.entries.push((name.trim().to_string(), values)),
        }
    }

    /// Removes one value of the header `name`; the header goes once it has none left.
    pub fn remove(&mut self, name: &str, value: &str) {
        if let Some(i) = self.position(name) {
            self.entries[i].1.retain(|v| v != value);
            if self.entries[i].1.is_empty() {
                self.entries.remove(i);
            }
        }
    }

    /// Removes the header `name` and all its values.
    pub fn remove_all(&mut self, name: &str) {
        if let Some(i) = self.position(name) {
            self.entries.remove(i);
        }
    }

    /// Removes every header.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Whether there is no header.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// How many headers there are (a header with several values counts once).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Every header with its values, in insertion order, each name spelled as it was
    /// first given.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[String])> {
        self.entries.iter().map(|(n, v)| (n.as_str(), v.as_slice()))
    }

    /// Calls `f` with each header and its values, in insertion order.
    pub fn for_each(&self, mut f: impl FnMut(&str, &[String])) {
        for (name, values) in self.iter() {
            f(name, values);
        }
    }

    /// The headers as a map from the **lower-case** name to the values.
    pub fn map(&self) -> BTreeMap<String, Vec<String>> {
        self.entries
            .iter()
            .map(|(n, v)| (n.to_ascii_lowercase(), v.clone()))
            .collect()
    }

    /// Sets every header of `other` here, replacing the values of a header both have.
    pub(crate) fn overlay(&mut self, other: &Headers) {
        for (name, values) in other.iter() {
            self.set_all(name, values.to_vec());
        }
    }
}

impl fmt::Display for Headers {
    /// One `name: value` line per value.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, values) in self.iter() {
            for value in values {
                writeln!(f, "{name}: {value}")?;
            }
        }
        Ok(())
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for Headers {
    /// Each pair is [`add`](Headers::add)ed: a name given twice keeps both values.
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut headers = Headers::new();
        headers.extend(iter);
        headers
    }
}

impl<K: Into<String>, V: Into<String>> Extend<(K, V)> for Headers {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, iter: I) {
        for (name, value) in iter {
            self.add(name, value);
        }
    }
}

impl<K: Into<String>, V: Into<String>, const N: usize> From<[(K, V); N]> for Headers {
    fn from(pairs: [(K, V); N]) -> Self {
        pairs.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_case_insensitive_and_keep_their_first_spelling() {
        let mut h = Headers::new();
        h.set("X-Token", "a");
        h.set("x-token", "b");
        assert_eq!(h.len(), 1);
        assert_eq!(h.value("X-TOKEN"), Some("b"));
        assert_eq!(h.iter().next().map(|(n, _)| n), Some("X-Token"));
    }

    #[test]
    fn several_values_and_their_removal() {
        let mut h: Headers = [("Set-Cookie", "a=1"), ("set-cookie", "b=2")].into();
        assert_eq!(h.get("set-cookie").unwrap(), ["a=1", "b=2"]);
        assert_eq!(h.value("set-cookie"), Some("a=1"));
        h.remove("SET-COOKIE", "a=1");
        assert_eq!(h.get("set-cookie").unwrap(), ["b=2"]);
        h.remove("set-cookie", "b=2");
        assert!(!h.contains("set-cookie") && h.is_empty());
    }

    #[test]
    fn display_and_map() {
        let h: Headers = [("A", "1"), ("b", "2"), ("a", "3")].into();
        assert_eq!(h.to_string(), "A: 1\nA: 3\nb: 2\n");
        assert_eq!(
            h.map().get("a").unwrap(),
            &vec!["1".to_string(), "3".into()]
        );
    }

    #[test]
    fn overlay_replaces_whole_headers() {
        let mut base: Headers = [("Accept", "a"), ("X", "1")].into();
        base.overlay(&[("accept", "b")].into());
        assert_eq!(base.get("ACCEPT").unwrap(), ["b"]);
        assert_eq!(base.value("x"), Some("1"));
    }
}
