// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Just enough XML for a manifest** (milestone 862): elements with their attributes and
//! children, where each sits in the text. Text between elements, comments, declarations and
//! processing instructions are skipped; a manifest's meaning is in its elements.

/// An element: its name, its attributes as written (values unescaped of nothing), its
/// children, and the bytes `[start, end)` it covers in the text it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
    pub start: usize,
    pub end: usize,
}

impl Element {
    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The element as one line, attributes in order of name: two elements that mean the same
    /// write the same, whatever their quotes, spacing or attribute order.
    pub(crate) fn canonical(&self) -> String {
        let mut attributes = self.attributes.clone();
        attributes.sort();
        let mut out = format!("<{}", self.name);
        for (name, value) in &attributes {
            out.push_str(&format!(" {name}=\"{}\"", value.replace('"', "&quot;")));
        }
        if self.children.is_empty() {
            out.push_str("/>");
        } else {
            out.push('>');
            for child in &self.children {
                out.push_str(&child.canonical());
            }
            out.push_str(&format!("</{}>", self.name));
        }
        out
    }
}

/// The top-level elements of `text`.
pub(crate) fn parse(text: &str) -> Result<Vec<Element>, String> {
    let mut reader = Reader { text, at: 0 };
    let elements = reader.content(None)?;
    Ok(elements)
}

/// The one element `text` holds, and nothing else but blanks.
pub(crate) fn one(text: &str) -> Result<Element, String> {
    let mut elements = parse(text)?;
    if elements.len() != 1 {
        return Err(format!("it holds {} elements, not one", elements.len()));
    }
    Ok(elements.remove(0))
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    /// Elements until the closing tag of `parent`, or the end when there is none.
    fn content(&mut self, parent: Option<&str>) -> Result<Vec<Element>, String> {
        let mut elements = Vec::new();
        loop {
            let Some(lt) = self.rest().find('<') else {
                if let Some(parent) = parent {
                    return Err(format!("<{parent}> is never closed"));
                }
                if !self.rest().trim().is_empty() {
                    return Err("text outside any element".into());
                }
                self.at = self.text.len();
                return Ok(elements);
            };
            if parent.is_none() && !self.rest()[..lt].trim().is_empty() {
                return Err("text outside any element".into());
            }
            self.at += lt;
            let rest = self.rest();
            if rest.starts_with("<!--") {
                let end = rest.find("-->").ok_or("a comment is never closed")?;
                self.at += end + 3;
            } else if rest.starts_with("<![CDATA[") {
                // Text, whatever it looks like.
                let end = rest.find("]]>").ok_or("a CDATA section is never closed")?;
                self.at += end + 3;
            } else if rest.starts_with("<?") || rest.starts_with("<!") {
                let end = rest.find('>').ok_or("a declaration is never closed")?;
                self.at += end + 1;
            } else if let Some(after) = rest.strip_prefix("</") {
                let end = after.find('>').ok_or("a closing tag is never ended")?;
                let name = after[..end].trim();
                return match parent {
                    Some(parent) if parent == name => {
                        self.at += 2 + end + 1;
                        Ok(elements)
                    }
                    Some(parent) => Err(format!("</{name}> closes <{parent}>")),
                    None => Err(format!("</{name}> closes nothing")),
                };
            } else {
                elements.push(self.element()?);
            }
        }
    }

    /// The element starting at `<`.
    fn element(&mut self) -> Result<Element, String> {
        let start = self.at;
        self.at += 1;
        let name = self.name();
        if name.is_empty() {
            return Err("an element has no name".into());
        }
        let mut attributes = Vec::new();
        loop {
            self.blanks();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.at += 2;
                return Ok(Element {
                    name,
                    attributes,
                    children: Vec::new(),
                    start,
                    end: self.at,
                });
            }
            if rest.starts_with('>') {
                self.at += 1;
                let children = self.content(Some(&name))?;
                return Ok(Element {
                    name,
                    attributes,
                    children,
                    start,
                    end: self.at,
                });
            }
            let attribute = self.name();
            if attribute.is_empty() {
                return Err(format!("<{name}> has something that is not an attribute"));
            }
            self.blanks();
            if !self.rest().starts_with('=') {
                return Err(format!("<{name}> {attribute} has no value"));
            }
            self.at += 1;
            self.blanks();
            let quote = self
                .rest()
                .chars()
                .next()
                .filter(|c| *c == '"' || *c == '\'')
                .ok_or_else(|| format!("<{name}> {attribute}'s value is not quoted"))?;
            self.at += 1;
            let end = self
                .rest()
                .find(quote)
                .ok_or_else(|| format!("<{name}> {attribute}'s value is never closed"))?;
            let value = self.rest()[..end].to_string();
            self.at += end + 1;
            attributes.push((attribute, value));
        }
    }

    fn name(&mut self) -> String {
        let name: String = self
            .rest()
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
            .collect();
        self.at += name.len();
        name
    }

    fn blanks(&mut self) {
        let skipped = self.rest().len() - self.rest().trim_start().len();
        self.at += skipped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_read_with_their_places() {
        let text = r#"<?xml version="1.0"?><!-- x --><manifest a="1"><uses-permission android:name='x.Y' /><application><activity android:name = "A"><meta-data android:name="m"/></activity></application></manifest>"#;
        let top = parse(text).unwrap();
        assert_eq!(top.len(), 1);
        let manifest = &top[0];
        assert_eq!(manifest.name, "manifest");
        assert_eq!(manifest.children[0].attribute("android:name"), Some("x.Y"));
        let application = &manifest.children[1];
        let activity = &application.children[0];
        assert_eq!(activity.attribute("android:name"), Some("A"));
        assert_eq!(
            &text[activity.start..activity.end],
            r#"<activity android:name = "A"><meta-data android:name="m"/></activity>"#
        );
        assert_eq!(manifest.end, text.len());
    }

    #[test]
    fn the_same_element_written_two_ways_is_one() {
        let a = one(r#"<service  android:exported="false" android:name="a.B"/>"#).unwrap();
        let b = one("<service android:name='a.B'\n android:exported = 'false'></service>").unwrap();
        assert_eq!(a.canonical(), b.canonical());
        assert_eq!(
            a.canonical(),
            r#"<service android:exported="false" android:name="a.B"/>"#
        );
    }

    #[test]
    fn what_a_cdata_section_holds_is_text() {
        let a = one("<a><![CDATA[ <b> & </c> > ]]><d/></a>").unwrap();
        assert_eq!(a.children.len(), 1);
        assert_eq!(a.children[0].name, "d");
        assert!(one("<a><![CDATA[ </a>")
            .unwrap_err()
            .contains("never closed"));
    }

    #[test]
    fn broken_text_is_refused() {
        assert!(one("<a/><b/>").unwrap_err().contains("2 elements"));
        assert!(one("<a>").unwrap_err().contains("never closed"));
        assert!(one("<a></b>").unwrap_err().contains("closes <a>"));
        assert!(one("<a x=1/>").unwrap_err().contains("not quoted"));
        assert!(one("<a x/>").unwrap_err().contains("no value"));
        assert!(one("hello <a/>")
            .unwrap_err()
            .contains("outside any element"));
        assert!(one("<a/> hello")
            .unwrap_err()
            .contains("outside any element"));
    }
}
