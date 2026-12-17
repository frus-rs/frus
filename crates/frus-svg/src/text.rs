// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **`<text>` drawn as glyph outlines**, shaped by frus's own text stack.
//!
//! The parser resolves everything about a picture but its words: it would lay them out with
//! a font stack of its own, which frus does not carry. So text is laid out here, before the
//! parser sees the file, and every `<text>` element is replaced by what the parser does
//! understand — groups carrying the element's and its `<tspan>`s' attributes (paint,
//! transform, opacity, classes, styles), each holding a placeholder rectangle with a
//! reserved `id`. The parser then resolves for each placeholder what it resolves for any
//! shape: its fill and stroke (gradients, inherited values and style sheets included), its
//! transform from any depth of groups and `<use>`, its place among the other shapes, its
//! clip and mask. Where the picture is turned into shapes, a placeholder is swapped for the
//! glyph outlines laid out here.
//!
//! A placeholder covers the whole text element's glyphs, so a gradient or a filter region
//! given in `objectBoundingBox` units spans the text, as it would.
//!
//! What is laid out: `x`, `y`, `dx` and `dy` (single values and lists, one per character),
//! `rotate` (each glyph turned about its start), `<tspan>` and `<a>` with their own positions
//! and styles, `<textPath>` (the glyphs along a path or a shape, each turned about its middle
//! to follow it, `startOffset` in lengths or percentages), `textLength` and `lengthAdjust`,
//! `text-anchor` per text chunk, `text-decoration` (underline, overline, line-through, in the
//! paint of the element that asks for it), `writing-mode` (vertical text, the scripts written
//! upright standing up), `font-family` lists, `font-size` (lengths, `em`, percentages and
//! keywords), `font-weight` (numbers, `bold`, `bolder`, `lighter`), `font-style`,
//! `letter-spacing`, and `xml:space`. These are read from attributes, `style` attributes and
//! the picture's `<style>` sheets. The layout follows the reference renderer's: the same
//! clusters, the same order of `textLength`, anchoring and placing along a path.

use std::collections::HashMap;
use std::fmt::Write as _;

use frus_core::{Affine, FillRule, Path, PathVerb, Point};
use usvg::roxmltree::{self, Node, NodeId};

/// The `id` prefix of a placeholder; the number after it indexes [`Prepared::spans`].
pub(crate) const MARKER: &str = "__frus_text_";

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

/// A picture's text laid out, and its source rewritten for the parser.
pub(crate) struct Prepared {
    /// The source, every `<text>` replaced by placeholders.
    pub source: String,
    /// The glyph outlines of each placeholder, in its text element's own coordinates.
    pub spans: Vec<Path>,
    /// What the text uses that is not drawn.
    pub notes: Vec<&'static str>,
}

/// Lays out the text of `source`. `None` when it has no text, or is not XML the
/// parser would read: it is then parsed as it is.
pub(crate) fn prepare(source: &str) -> Option<Prepared> {
    if !source.contains("text") {
        return None;
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(source, options).ok()?;
    let texts: Vec<Node> = doc.descendants().filter(|n| is_svg(*n, "text")).collect();
    if texts.is_empty() {
        return None;
    }
    let css: String = doc
        .descendants()
        .filter(|n| is_svg(*n, "style"))
        .flat_map(|n| n.children().filter_map(|c| c.text()))
        .collect::<Vec<_>>()
        .join("\n");
    let styles = Styles::new(&css);
    let mut out = Prepared {
        source: String::with_capacity(source.len()),
        spans: Vec::new(),
        notes: Vec::new(),
    };
    let mut copied = 0;
    for text in texts {
        let range = text.range();
        if range.start < copied {
            continue; // inside a text already replaced (not valid SVG, but not ours to draw)
        }
        out.source.push_str(&source[copied..range.start]);
        let markup = layout(text, &styles, &mut out.spans, &mut out.notes);
        out.source.push_str(&markup);
        copied = range.end;
    }
    out.source.push_str(&source[copied..]);
    Some(out)
}

fn is_svg(node: Node, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node.tag_name().namespace() == Some(SVG_NS)
}

fn note(notes: &mut Vec<&'static str>, what: &'static str) {
    if !notes.contains(&what) {
        notes.push(what);
    }
}

// --- Style: attributes, `style` attributes and style sheets ---

/// The picture's style sheets, their rules in the order they apply.
struct Styles<'css> {
    rules: Vec<simplecss::Rule<'css>>,
}

impl<'css> Styles<'css> {
    fn new(css: &'css str) -> Self {
        let mut rules = simplecss::StyleSheet::parse(css).rules;
        // Later and more specific rules win: applied last.
        rules.sort_by_key(|rule| rule.selector.specificity());
        Styles { rules }
    }

    /// The value `node` itself gives `name`: its `style` attribute, then the style sheets,
    /// then its attribute.
    fn specified(&self, node: Node, name: &str) -> Option<String> {
        if let Some(style) = node.attribute("style") {
            let declared = simplecss::DeclarationTokenizer::from(style)
                .filter(|d| d.name == name)
                .last();
            if let Some(d) = declared {
                return Some(d.value.trim().to_string());
            }
        }
        let element = XmlElement(node);
        let mut found = None;
        for rule in &self.rules {
            if rule.selector.matches(&element) {
                if let Some(d) = rule.declarations.iter().rev().find(|d| d.name == name) {
                    found = Some(d.value);
                }
            }
        }
        found
            .or_else(|| node.attribute(name))
            .map(|v| v.trim().to_string())
    }

    /// The value `node` has for an inherited property: its own, or its nearest ancestor's.
    fn inherited(&self, node: Node, name: &str) -> Option<String> {
        let mut at = Some(node);
        while let Some(node) = at {
            match self.specified(node, name) {
                Some(v) if v != "inherit" => return Some(v),
                _ => at = node.parent_element(),
            }
        }
        None
    }

    fn font_size(&self, node: Node) -> f32 {
        let parent = node
            .parent_element()
            .map_or(DEFAULT_FONT_SIZE, |p| self.font_size(p));
        match self.specified(node, "font-size") {
            Some(v) => font_size(&v, parent).unwrap_or(parent),
            None => parent,
        }
    }

    fn font_weight(&self, node: Node) -> u16 {
        let parent = node.parent_element().map_or(400, |p| self.font_weight(p));
        match self.specified(node, "font-weight").as_deref() {
            None | Some("inherit") => parent,
            Some("normal") => 400,
            Some("bold") => 700,
            // The relative weights, as CSS defines them.
            Some("bolder") => match parent {
                0..=349 => 400,
                350..=549 => 700,
                _ => 900,
            },
            Some("lighter") => match parent {
                0..=549 => 100,
                550..=749 => 400,
                _ => 700,
            },
            Some(v) => v
                .parse::<f32>()
                .ok()
                .filter(|w| (1.0..=1000.0).contains(w))
                .map_or(parent, |w| w as u16),
        }
    }

    fn font(&self, node: Node) -> Font {
        let size = self.font_size(node);
        let families = self
            .inherited(node, "font-family")
            .map(|list| {
                list.split(',')
                    .map(|f| f.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
                    .filter(|f| !f.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let italic = matches!(
            self.inherited(node, "font-style").as_deref(),
            Some("italic" | "oblique")
        );
        let letter_spacing = self
            .inherited(node, "letter-spacing")
            .and_then(|v| length(&v, size))
            .unwrap_or(0.0);
        let anchor = match self.inherited(node, "text-anchor").as_deref() {
            Some("middle") => Anchor::Middle,
            Some("end") => Anchor::End,
            _ => Anchor::Start,
        };
        Font {
            families,
            size,
            weight: self.font_weight(node),
            italic,
            letter_spacing,
            anchor,
        }
    }
}

/// A browser's `medium`.
const DEFAULT_FONT_SIZE: f32 = 16.0;

/// A `font-size` value, `parent` being the inherited size.
fn font_size(value: &str, parent: f32) -> Option<f32> {
    let keyword = match value {
        "xx-small" => Some(9.0),
        "x-small" => Some(10.0),
        "small" => Some(13.0),
        "medium" => Some(16.0),
        "large" => Some(18.0),
        "x-large" => Some(24.0),
        "xx-large" => Some(32.0),
        "larger" => Some(parent * 1.2),
        "smaller" => Some(parent / 1.2),
        _ => None,
    };
    let size = match keyword {
        Some(size) => size,
        None => match value.strip_suffix('%') {
            Some(p) => p.trim().parse::<f32>().ok()? / 100.0 * parent,
            None => length(value, parent)?,
        },
    };
    (size.is_finite() && size >= 0.0).then_some(size)
}

/// A length in user units, `em` being `font_size`. Percentages are not read.
fn length(value: &str, font_size: f32) -> Option<f32> {
    let value = value.trim();
    if value == "normal" {
        return Some(0.0);
    }
    let split = value
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let n: f32 = number.trim().parse().ok()?;
    let scale = match unit.trim() {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        "em" => font_size,
        "ex" => font_size / 2.0,
        _ => return None,
    };
    Some(n * scale).filter(|v| v.is_finite())
}

/// A list of lengths, as `x`, `y`, `dx` and `dy` give them.
fn lengths(value: &str, font_size: f32) -> Vec<Option<f32>> {
    value
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| length(s, font_size))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Debug, PartialEq)]
struct Font {
    families: Vec<String>,
    size: f32,
    weight: u16,
    italic: bool,
    letter_spacing: f32,
    anchor: Anchor,
}

/// A roxmltree element as the style sheet matcher sees one.
#[derive(Clone, Copy)]
struct XmlElement<'a, 'input>(Node<'a, 'input>);

impl simplecss::Element for XmlElement<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(XmlElement)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(XmlElement)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, local_name: &str, operator: simplecss::AttributeOperator) -> bool {
        self.0
            .attribute(local_name)
            .is_some_and(|v| operator.matches(v))
    }

    fn pseudo_class_matches(&self, class: simplecss::PseudoClass) -> bool {
        matches!(class, simplecss::PseudoClass::FirstChild)
            && self.0.prev_sibling_element().is_none()
    }
}

// --- Layout ---

/// One character of a text element, after its white space is handled.
struct Char {
    c: char,
    /// The span (a run of characters from one text node) it belongs to.
    span: usize,
    x: Option<f32>,
    y: Option<f32>,
    dx: f32,
    dy: f32,
    /// Its own turn, in degrees (`rotate`).
    rotate: f32,
    /// The `<textPath>` it is laid along: an index into the text's paths.
    on_path: Option<usize>,
}

/// The characters of one text node, and the element that styles them.
struct Span<'a, 'input> {
    owner: Node<'a, 'input>,
    font: Font,
    /// Its glyphs, as they are laid out.
    path: Path,
}

/// What `text-anchor` moves: the characters from one absolute position to the next.
struct Chunk {
    anchor: Anchor,
    /// Where it starts along its line, before it is anchored.
    start: f32,
    on_path: Option<usize>,
}

/// The glyphs that draw one character (or the several a ligature joins), placed together.
struct Cluster {
    span: usize,
    chunk: usize,
    /// The first character it draws.
    ch: usize,
    /// Where it starts along its line, and its baseline: on a path, the distance along it
    /// and the shift across it.
    x: f32,
    y: f32,
    advance: f32,
    /// How much `lengthAdjust="spacingAndGlyphs"` widened it.
    scale: f32,
    /// Its outlines, its start on the baseline at the origin.
    glyphs: Path,
    metrics: frus_text::LineMetrics,
}

/// Lays out `text`, appends its spans' outlines to `spans`, and returns the markup that
/// stands in for it.
fn layout(
    text: Node,
    styles: &Styles,
    spans: &mut Vec<Path>,
    notes: &mut Vec<&'static str>,
) -> String {
    let mut chars = Vec::new();
    let mut local = Vec::new();
    let mut ranges = HashMap::new();
    let mut paths = Vec::new();
    collect(
        text,
        styles,
        &mut chars,
        &mut local,
        &mut ranges,
        &mut paths,
        None,
        notes,
    );
    // Default white space: a trailing space goes, as the leading ones did.
    if chars.last().is_some_and(|c: &Char| c.c == ' ') && !preserves_space(text) {
        chars.pop();
    }
    positions(text, styles, &mut chars, &ranges);

    // Vertical text is laid out along a horizontal line, then turned a quarter clockwise:
    // the line's `x` is the picture's `y`, its `y` the picture's `-x`.
    let vertical = styles
        .inherited(text, "writing-mode")
        .is_some_and(|v| v.starts_with("tb") || v.starts_with("vertical"));
    if vertical {
        for ch in chars.iter_mut().filter(|ch| ch.on_path.is_none()) {
            (ch.x, ch.y) = (ch.y, ch.x.map(|x| -x));
            (ch.dx, ch.dy) = (ch.dy, -ch.dx);
        }
    }

    let (mut clusters, chunks) = flow(&chars, &local, &paths);
    text_lengths(text, styles, &ranges, &mut clusters);
    anchor(&chunks, &mut clusters);

    // Each cluster's place: from its own frame (its start on the baseline at the origin)
    // into the text element's coordinates. `None` for one off the end of its path.
    let quarter = Affine::rotation(std::f32::consts::FRAC_PI_2);
    let frames: Vec<Option<Affine>> = clusters
        .iter()
        .map(|c| {
            let own =
                Affine::scale(c.scale, 1.0).then(Affine::rotation(chars[c.ch].rotate.to_radians()));
            match chunks[c.chunk].on_path {
                Some(p) => {
                    let path = paths[p].as_ref()?;
                    // Turned about its middle, which sits on the path.
                    let middle = c.x + path.start + c.advance / 2.0;
                    let (at, angle) = path.line.at(middle)?;
                    Some(
                        own.then(Affine::translation(-c.advance / 2.0, c.y))
                            .then(Affine::rotation(angle))
                            .then(Affine::translation(at.x, at.y)),
                    )
                }
                None if vertical => Some(own.then(Affine::translation(c.x, c.y)).then(quarter)),
                None => Some(own.then(Affine::translation(c.x, c.y))),
            }
        })
        .collect();

    for (c, frame) in clusters.iter().zip(&frames) {
        let Some(frame) = *frame else {
            continue;
        };
        let mut glyphs = Affine::IDENTITY;
        if vertical && chunks[c.chunk].on_path.is_none() {
            // Across a vertical line a glyph's box is centred on it. Characters written
            // upright (Han, kana, Hangul) are turned back to stand up in it.
            let m = c.metrics;
            let middle = (m.ascent - m.descent) / 2.0;
            glyphs = if upright(chars[c.ch].c) {
                Affine::rotation(-std::f32::consts::FRAC_PI_2)
                    .about(Point::new(c.advance / c.scale / 2.0, -middle))
                    .then(Affine::translation(0.0, middle))
            } else {
                Affine::translation(0.0, middle)
            };
        }
        let placed = transformed(&c.glyphs, glyphs.then(frame));
        let span = &mut local[c.span];
        span.path = std::mem::take(&mut span.path).append(placed);
    }

    // Decorations, drawn in the paint of the element that asks for them: lines under and
    // over the text beneath it, a line through it above.
    let turned: Vec<bool> = clusters.iter().map(|c| chars[c.ch].rotate != 0.0).collect();
    let mut below = Vec::new();
    let mut above = Vec::new();
    for element in text.descendants().filter(|n| n.is_element()) {
        let Some(value) = styles.specified(element, "text-decoration") else {
            continue;
        };
        let Some(&(start, end)) = ranges.get(&element.id()) else {
            continue;
        };
        for (word, under) in [
            ("underline", true),
            ("overline", true),
            ("line-through", false),
        ] {
            if !value.split_whitespace().any(|w| w == word) {
                continue;
            }
            let lines = Lines {
                clusters: &clusters,
                frames: &frames,
                chunks: &chunks,
                turned: &turned,
                vertical,
            };
            let path = lines.decoration((start, end), word);
            if path.is_empty() {
                continue;
            }
            let span = Span {
                owner: element,
                font: styles.font(element),
                path,
            };
            if under {
                below.push(span);
            } else {
                above.push(span);
            }
        }
    }
    let local: Vec<Span> = below.into_iter().chain(local).chain(above).collect();

    // The text's box, which every placeholder covers.
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for span in &local {
        if let Some(b) = path_bounds(&span.path) {
            bounds = Some(match bounds {
                None => b,
                Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
            });
        }
    }

    let mut markup = String::new();
    // A clip path takes shapes, not groups: there each placeholder is a bare path carrying
    // the text's transform, and the clip is the glyphs whatever their paint.
    let in_clip = text.ancestors().any(|n| is_svg(n, "clipPath"));
    let transform = text
        .attribute("transform")
        .map(|t| format!(r#" transform="{}""#, escaped(t)))
        .unwrap_or_default();
    if !in_clip {
        open_group(&mut markup, text, true);
    }
    if let Some((x0, y0, x1, y1)) = bounds {
        // A box with no width or height would not be a shape.
        let (x1, y1) = (x1.max(x0 + 0.01), y1.max(y0 + 0.01));
        for span in local {
            if span.path.is_empty() {
                continue;
            }
            let wrappers: Vec<Node> = if in_clip {
                Vec::new()
            } else {
                span.owner
                    .ancestors()
                    .take_while(|n| *n != text)
                    .filter(|n| n.is_element())
                    .collect()
            };
            let own_transform = if in_clip { transform.as_str() } else { "" };
            for wrapper in wrappers.iter().rev() {
                open_group(&mut markup, *wrapper, false);
            }
            let _ = write!(
                markup,
                r#"<path id="{MARKER}{}"{own_transform} d="M{x0} {y0}H{x1}V{y1}H{x0}Z"/>"#,
                spans.len()
            );
            spans.push(span.path);
            for _ in &wrappers {
                markup.push_str("</g>");
            }
        }
    }
    if !in_clip {
        markup.push_str("</g>");
    }
    markup
}

/// The characters shaped into clusters along their lines, and the chunks they fall in.
///
/// Runs of characters are shaped together: one span, no position of their own after the
/// first. Chunks — what `text-anchor` moves — start at every absolute position and where a
/// `<textPath>` starts or ends.
fn flow(chars: &[Char], local: &[Span], paths: &[Option<OnPath>]) -> (Vec<Cluster>, Vec<Chunk>) {
    struct Run {
        span: usize,
        text: String,
        /// Each character's first byte in `text`.
        starts: Vec<usize>,
        /// The index of its first character.
        first: usize,
        x: f32,
        y: f32,
        chunk: usize,
    }
    let mut clusters = Vec::new();
    let mut chunks: Vec<Chunk> = Vec::new();
    let (mut cx, mut cy) = (0.0_f32, 0.0_f32);
    let mut open: Option<Run> = None;
    let flush = |open: &mut Option<Run>, cx: &mut f32, clusters: &mut Vec<Cluster>| {
        let Some(run) = open.take() else {
            return;
        };
        let font = &local[run.span].font;
        let families: Vec<&str> = font.families.iter().map(String::as_str).collect();
        let line = frus_text::outline_text(
            &run.text,
            &frus_text::OutlineStyle {
                families: &families,
                size: font.size,
                weight: font.weight,
                italic: font.italic,
                letter_spacing: font.letter_spacing,
            },
        );
        *cx = run.x + line.advance;
        // The glyphs grouped by the character they start at, in the order they are drawn.
        let mut groups: Vec<(usize, f32, f32, Vec<&Path>)> = Vec::new();
        for glyph in &line.glyphs {
            let k = run
                .starts
                .partition_point(|&b| b <= glyph.text.start)
                .max(1)
                - 1;
            match groups.iter_mut().find(|g| g.0 == k) {
                Some(group) => {
                    group.1 = group.1.min(glyph.x);
                    group.2 += glyph.advance;
                    group.3.push(&glyph.path);
                }
                None => groups.push((k, glyph.x, glyph.advance, vec![&glyph.path])),
            }
        }
        for (k, x, advance, outlines) in groups {
            let mut glyphs = Path::new().with_fill_rule(FillRule::NonZero);
            for outline in outlines {
                glyphs = glyphs.append(outline.translated(-x, 0.0));
            }
            clusters.push(Cluster {
                span: run.span,
                chunk: run.chunk,
                ch: run.first + k,
                x: run.x + x,
                y: run.y,
                advance,
                scale: 1.0,
                glyphs,
                metrics: line.metrics,
            });
        }
    };
    for (i, ch) in chars.iter().enumerate() {
        let path_changes = i == 0 || chars[i - 1].on_path != ch.on_path;
        let new_chunk = path_changes || ch.x.is_some() || ch.y.is_some();
        let breaks = new_chunk
            || ch.dx != 0.0
            || ch.dy != 0.0
            || open.as_ref().is_some_and(|run| run.span != ch.span);
        if breaks {
            flush(&mut open, &mut cx, &mut clusters);
        }
        if path_changes && i > 0 {
            match ch.on_path {
                // A path's characters start at its start, and are shifted across it only
                // by `dy`.
                Some(_) => (cx, cy) = (0.0, 0.0),
                // After one, the text goes on from where its last character ended.
                None => {
                    let end = chars[i - 1]
                        .on_path
                        .and_then(|p| paths[p].as_ref())
                        .and_then(|path| path.line.at(cx + path.start));
                    if let Some((at, _)) = end {
                        (cx, cy) = (at.x, at.y);
                    }
                }
            }
        }
        if let Some(x) = ch.x {
            cx = x;
        }
        if let (Some(y), None) = (ch.y, ch.on_path) {
            cy = y;
        }
        cx += ch.dx;
        cy += ch.dy;
        if new_chunk {
            chunks.push(Chunk {
                anchor: local[ch.span].font.anchor,
                start: cx,
                on_path: ch.on_path,
            });
        }
        if breaks {
            open = Some(Run {
                span: ch.span,
                text: String::new(),
                starts: Vec::new(),
                first: i,
                x: cx,
                y: cy,
                chunk: chunks.len() - 1,
            });
        }
        if let Some(run) = open.as_mut() {
            run.starts.push(run.text.len());
            run.text.push(ch.c);
        }
    }
    flush(&mut open, &mut cx, &mut clusters);
    (clusters, chunks)
}

/// `textLength`: each element that gives one has its characters spread, or stretched
/// (`lengthAdjust="spacingAndGlyphs"`), to that length, and what follows it on its line
/// moved by the difference. Inner elements first, as their length is part of their
/// parent's.
fn text_lengths(
    text: Node,
    styles: &Styles,
    ranges: &HashMap<NodeId, (usize, usize)>,
    clusters: &mut [Cluster],
) {
    let elements: Vec<Node> = text.descendants().filter(|n| n.is_element()).collect();
    for element in elements.into_iter().rev() {
        let Some(target) = element
            .attribute("textLength")
            .and_then(|v| length(v, styles.font_size(element)))
            .filter(|v| *v >= 0.0)
        else {
            continue;
        };
        let Some(&(start, end)) = ranges.get(&element.id()) else {
            continue;
        };
        let mut members: Vec<usize> = (0..clusters.len())
            .filter(|&i| (start..end).contains(&clusters[i].ch))
            .collect();
        let Some(&first) = members.first() else {
            continue;
        };
        members.sort_by(|&a, &b| clusters[a].x.total_cmp(&clusters[b].x));
        let chunk = clusters[first].chunk;
        let left = members
            .iter()
            .map(|&i| clusters[i].x)
            .fold(f32::INFINITY, f32::min);
        let right = members
            .iter()
            .map(|&i| clusters[i].x + clusters[i].advance)
            .fold(f32::NEG_INFINITY, f32::max);
        let natural = right - left;
        let stretch = element.attribute("lengthAdjust") == Some("spacingAndGlyphs");
        if stretch {
            if natural <= 0.0 {
                continue;
            }
            let factor = target / natural;
            for &i in &members {
                let c = &mut clusters[i];
                c.x = left + (c.x - left) * factor;
                c.advance *= factor;
                c.scale *= factor;
            }
        } else {
            if members.len() < 2 {
                continue;
            }
            let gap = (target - natural) / (members.len() - 1) as f32;
            for (k, &i) in members.iter().enumerate() {
                clusters[i].x += gap * k as f32;
            }
        }
        for c in clusters.iter_mut() {
            if c.chunk == chunk && c.ch >= end {
                c.x += target - natural;
            }
        }
    }
}

/// `text-anchor`: each chunk moved by its share of its own advance.
fn anchor(chunks: &[Chunk], clusters: &mut [Cluster]) {
    let mut ends: Vec<f32> = chunks.iter().map(|c| c.start).collect();
    for c in clusters.iter() {
        ends[c.chunk] = ends[c.chunk].max(c.x + c.advance);
    }
    for c in clusters.iter_mut() {
        let chunk = &chunks[c.chunk];
        let width = ends[c.chunk] - chunk.start;
        c.x += match chunk.anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => -width / 2.0,
            Anchor::End => -width,
        };
    }
}

/// What a decoration is drawn along: the laid-out clusters and their places.
struct Lines<'l> {
    clusters: &'l [Cluster],
    frames: &'l [Option<Affine>],
    chunks: &'l [Chunk],
    /// Which clusters `rotate` turns.
    turned: &'l [bool],
    vertical: bool,
}

impl Lines<'_> {
    /// The rectangles of one decoration (`word`) under the characters `range`. Along a
    /// straight line, one rectangle per stretch of clusters that follow each other; on a
    /// path or turned, one per cluster, turned with it.
    fn decoration(&self, (start, end): (usize, usize), word: &str) -> Path {
        let clusters = self.clusters;
        let mut members: Vec<usize> = (0..clusters.len())
            .filter(|&i| (start..end).contains(&clusters[i].ch) && self.frames[i].is_some())
            .collect();
        members.sort_by(|&a, &b| {
            (clusters[a].chunk, clusters[a].x)
                .partial_cmp(&(clusters[b].chunk, clusters[b].x))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // Whether a cluster sits on a straight line, unturned: those are joined.
        let joins = |i: usize| self.chunks[clusters[i].chunk].on_path.is_none() && !self.turned[i];
        let mut path = Path::new().with_fill_rule(FillRule::NonZero);
        let mut k = 0;
        while k < members.len() {
            let first = members[k];
            let c = &clusters[first];
            let mut width = c.advance;
            let mut next = k + 1;
            // The line also runs under the room spacing put between them.
            while next < members.len() && joins(first) && joins(members[next]) {
                let n = &clusters[members[next]];
                if n.chunk != c.chunk || n.y != c.y || n.scale != c.scale {
                    break;
                }
                width = n.x + n.advance - c.x;
                next += 1;
            }
            let m = c.metrics;
            let height = m.ascent + m.descent;
            let middle = match (word, self.vertical) {
                ("underline", false) => m.underline,
                ("overline", false) => -m.ascent,
                ("line-through", false) => m.strikeout,
                ("underline", true) => height / 2.0,
                ("overline", true) => -height / 2.0,
                _ => 0.0,
            };
            let half = m.thickness / 2.0;
            let w = width / c.scale;
            let rect = Path::new()
                .with_fill_rule(FillRule::NonZero)
                .move_to(Point::new(0.0, middle - half))
                .line_to(Point::new(w, middle - half))
                .line_to(Point::new(w, middle + half))
                .line_to(Point::new(0.0, middle + half))
                .close();
            if let Some(frame) = self.frames[first] {
                path = path.append(transformed(&rect, frame));
            }
            k = next;
        }
        path
    }
}

/// Whether `c` stands upright in a vertical line: the scripts written that way (Han, kana,
/// Hangul, Yi, their punctuation and full-width forms). Other characters lie on their side.
fn upright(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11FF
            | 0x2E80..=0x2FFF
            | 0x3000..=0x30FF
            | 0x3100..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7FF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE1F
            | 0xFE30..=0xFE4F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F000..=0x1FAFF
            | 0x20000..=0x3FFFF
    )
}

/// The characters under `node`, with their white space handled, and each element's range
/// of them.
#[allow(clippy::too_many_arguments)]
fn collect<'a, 'input>(
    node: Node<'a, 'input>,
    styles: &Styles,
    chars: &mut Vec<Char>,
    spans: &mut Vec<Span<'a, 'input>>,
    ranges: &mut HashMap<NodeId, (usize, usize)>,
    paths: &mut Vec<Option<OnPath>>,
    on_path: Option<usize>,
    notes: &mut Vec<&'static str>,
) {
    let start = chars.len();
    for child in node.children() {
        if child.is_text() {
            let Some(content) = child.text() else {
                continue;
            };
            let preserve = preserves_space(node);
            let span = spans.len();
            spans.push(Span {
                owner: node,
                font: styles.font(node),
                path: Path::new().with_fill_rule(FillRule::NonZero),
            });
            for c in content.chars() {
                let c = match c {
                    '\n' | '\r' if !preserve => continue,
                    '\n' | '\r' | '\t' => ' ',
                    c => c,
                };
                // Default white space: no leading space, and no two in a row.
                if c == ' ' && !preserve && chars.last().is_none_or(|last: &Char| last.c == ' ') {
                    continue;
                }
                chars.push(Char {
                    c,
                    span,
                    x: None,
                    y: None,
                    dx: 0.0,
                    dy: 0.0,
                    rotate: 0.0,
                    on_path,
                });
            }
        } else if is_svg(child, "tspan") || is_svg(child, "a") {
            collect(child, styles, chars, spans, ranges, paths, on_path, notes);
        } else if is_svg(child, "textPath") && on_path.is_none() {
            // A path that cannot be found draws nothing, as in a browser.
            let Some(path) = on_path_of(child, styles) else {
                note(notes, "text on a path");
                continue;
            };
            paths.push(Some(path));
            let index = paths.len() - 1;
            collect(
                child,
                styles,
                chars,
                spans,
                ranges,
                paths,
                Some(index),
                notes,
            );
        }
    }
    ranges.insert(node.id(), (start, chars.len()));
}

fn preserves_space(node: Node) -> bool {
    node.ancestors()
        .find_map(|n| n.attribute((XML_NS, "space")))
        .is_some_and(|v| v == "preserve")
}

/// Every element's `x`, `y`, `dx`, `dy` and `rotate` given to its characters, an element's
/// own lists over its ancestors'.
fn positions(
    text: Node,
    styles: &Styles,
    chars: &mut [Char],
    ranges: &HashMap<NodeId, (usize, usize)>,
) {
    for element in text.descendants().filter(|n| n.is_element()) {
        let Some(&(start, end)) = ranges.get(&element.id()) else {
            continue;
        };
        let end = end.min(chars.len());
        let size = styles.font_size(element);
        for (name, set) in [
            ("x", (|c: &mut Char, v| c.x = Some(v)) as fn(&mut Char, f32)),
            ("y", |c, v| c.y = Some(v)),
            ("dx", |c, v| c.dx = v),
            ("dy", |c, v| c.dy = v),
        ] {
            let Some(list) = element.attribute(name) else {
                continue;
            };
            for (k, value) in lengths(list, size).into_iter().enumerate() {
                if start + k >= end {
                    break;
                }
                if let Some(v) = value {
                    set(&mut chars[start + k], v);
                }
            }
        }
        // `rotate`: one angle per character, the last one for every character after it.
        if let Some(list) = element.attribute("rotate") {
            let angles: Vec<f32> = lengths(list, size).into_iter().flatten().collect();
            if let Some(&last) = angles.last() {
                for (k, ch) in chars[start.min(end)..end].iter_mut().enumerate() {
                    ch.rotate = angles.get(k).copied().unwrap_or(last);
                }
            }
        }
    }
}

// --- Text on a path ---

/// A `<textPath>`: the line its characters follow, and where along it they start.
struct OnPath {
    line: Polyline,
    start: f32,
}

/// The path a `<textPath>` follows: its own `path` (SVG 2) or the shape its `href` names,
/// with that shape's `transform`, in the text's coordinates. `None` when there is none.
fn on_path_of(text_path: Node, styles: &Styles) -> Option<OnPath> {
    let markup = match text_path.attribute("path") {
        Some(d) => format!(r#"<path d="{}"/>"#, escaped(d)),
        None => {
            let href = text_path
                .attribute("href")
                .or_else(|| text_path.attribute((XLINK_NS, "href")))?;
            let id = href.trim().strip_prefix('#')?;
            let shape = text_path
                .document()
                .descendants()
                .find(|n| n.is_element() && n.attribute("id") == Some(id))?;
            let name = shape.tag_name().name();
            let geometry: &[&str] = match name {
                "path" => &["d"],
                "rect" => &["x", "y", "width", "height", "rx", "ry"],
                "circle" => &["cx", "cy", "r"],
                "ellipse" => &["cx", "cy", "rx", "ry"],
                "line" => &["x1", "y1", "x2", "y2"],
                "polyline" | "polygon" => &["points"],
                _ => return None,
            };
            let mut markup = format!("<{name}");
            for attribute in geometry.iter().chain(&["transform"]) {
                if let Some(value) = shape.attribute(*attribute) {
                    let _ = write!(markup, r#" {attribute}="{}""#, escaped(value));
                }
            }
            markup.push_str("/>");
            markup
        }
    };
    // The parser reads the shape: painted, so it is kept whatever its size.
    let markup = markup.replacen("/>", r#" fill="black" stroke="black"/>"#, 1);
    let source = format!(r#"<svg xmlns="{SVG_NS}" width="1" height="1">{markup}</svg>"#);
    let tree = usvg::Tree::from_str(&source, &usvg::Options::default()).ok()?;
    let path = first_path(tree.root())?;
    let line = Polyline::of(path.data(), path.abs_transform());
    let total = line.length();
    if total <= 0.0 {
        return None;
    }
    let size = styles.font_size(text_path);
    let start = text_path
        .attribute("startOffset")
        .and_then(|v| match v.trim().strip_suffix('%') {
            Some(p) => p.trim().parse::<f32>().ok().map(|p| p / 100.0 * total),
            None => length(v, size),
        })
        .unwrap_or(0.0);
    Some(OnPath { line, start })
}

fn first_path(group: &usvg::Group) -> Option<&usvg::Path> {
    group.children().iter().find_map(|node| match node {
        usvg::Node::Path(path) => Some(path.as_ref()),
        usvg::Node::Group(group) => first_path(group),
        _ => None,
    })
}

/// A path flattened to line segments, each with its distance from the start. A move
/// between subpaths adds nothing to the distance.
struct Polyline {
    segments: Vec<(Point, Point, f32)>,
}

impl Polyline {
    /// Curves are cut into this many straight pieces.
    const PIECES: usize = 32;

    fn of(data: &usvg::tiny_skia_path::Path, transform: usvg::Transform) -> Polyline {
        use usvg::tiny_skia_path::PathSegment;
        let map = |p: usvg::tiny_skia_path::Point| {
            let mut p = p;
            transform.map_point(&mut p);
            Point::new(p.x, p.y)
        };
        let mut points: Vec<Vec<Point>> = Vec::new();
        let mut last = Point::new(0.0, 0.0);
        let mut first = last;
        for segment in data.segments() {
            match segment {
                PathSegment::MoveTo(p) => {
                    last = map(p);
                    first = last;
                    points.push(vec![last]);
                }
                PathSegment::LineTo(p) => {
                    last = map(p);
                    push(&mut points, last);
                }
                PathSegment::QuadTo(c, p) => {
                    let (a, c, b) = (last, map(c), map(p));
                    for k in 1..=Self::PIECES {
                        let t = k as f32 / Self::PIECES as f32;
                        let u = 1.0 - t;
                        push(
                            &mut points,
                            Point::new(
                                u * u * a.x + 2.0 * u * t * c.x + t * t * b.x,
                                u * u * a.y + 2.0 * u * t * c.y + t * t * b.y,
                            ),
                        );
                    }
                    last = b;
                }
                PathSegment::CubicTo(c1, c2, p) => {
                    let (a, c1, c2, b) = (last, map(c1), map(c2), map(p));
                    for k in 1..=Self::PIECES {
                        let t = k as f32 / Self::PIECES as f32;
                        let u = 1.0 - t;
                        let (w0, w1, w2, w3) =
                            (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        push(
                            &mut points,
                            Point::new(
                                w0 * a.x + w1 * c1.x + w2 * c2.x + w3 * b.x,
                                w0 * a.y + w1 * c1.y + w2 * c2.y + w3 * b.y,
                            ),
                        );
                    }
                    last = b;
                }
                PathSegment::Close => {
                    push(&mut points, first);
                    last = first;
                }
            }
        }
        fn push(points: &mut Vec<Vec<Point>>, p: Point) {
            match points.last_mut() {
                Some(subpath) => subpath.push(p),
                None => points.push(vec![p]),
            }
        }
        let mut segments = Vec::new();
        let mut distance = 0.0;
        for subpath in points {
            for pair in subpath.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let length = (b.x - a.x).hypot(b.y - a.y);
                if length > 0.0 {
                    segments.push((a, b, distance));
                    distance += length;
                }
            }
        }
        Polyline { segments }
    }

    fn length(&self) -> f32 {
        self.segments
            .last()
            .map_or(0.0, |&(a, b, d)| d + (b.x - a.x).hypot(b.y - a.y))
    }

    /// The point `distance` along the line and the line's direction there, in radians
    /// clockwise from the `x` axis. `None` before its start or past its end.
    fn at(&self, distance: f32) -> Option<(Point, f32)> {
        if !(0.0..=self.length()).contains(&distance) {
            return None;
        }
        let k = self
            .segments
            .partition_point(|&(_, _, d)| d <= distance)
            .max(1)
            - 1;
        let (a, b, d) = *self.segments.get(k)?;
        let length = (b.x - a.x).hypot(b.y - a.y);
        let t = ((distance - d) / length).clamp(0.0, 1.0);
        Some((
            Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t),
            (b.y - a.y).atan2(b.x - a.x),
        ))
    }
}

/// `path` through `transform`.
fn transformed(path: &Path, transform: Affine) -> Path {
    let p = |p: Point| transform.apply(p);
    let mut out = Path::new().with_fill_rule(path.fill_rule());
    for verb in path.verbs() {
        out = match *verb {
            PathVerb::MoveTo(a) => out.move_to(p(a)),
            PathVerb::LineTo(a) => out.line_to(p(a)),
            PathVerb::QuadTo { ctrl, to } => out.quad_to(p(ctrl), p(to)),
            PathVerb::CubicTo { c1, c2, to } => out.cubic_to(p(c1), p(c2), p(to)),
            PathVerb::Close => out.close(),
        };
    }
    out
}

// --- Paths ---

fn path_bounds(path: &Path) -> Option<(f32, f32, f32, f32)> {
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for verb in path.verbs() {
        let points = match *verb {
            PathVerb::MoveTo(p) | PathVerb::LineTo(p) => [Some(p), None, None],
            PathVerb::QuadTo { ctrl, to } => [Some(ctrl), Some(to), None],
            PathVerb::CubicTo { c1, c2, to } => [Some(c1), Some(c2), Some(to)],
            PathVerb::Close => [None, None, None],
        };
        for p in points.into_iter().flatten() {
            bounds = Some(match bounds {
                None => (p.x, p.y, p.x, p.y),
                Some(b) => (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y)),
            });
        }
    }
    bounds
}

// --- Markup ---

/// Opens a `<g>` carrying what the parser reads of `element`: everything but its text
/// positions — paint, opacity, transform, classes, style. A `<tspan>`'s `id` is not
/// repeated, and neither is what does not apply to one (opacity, filters, masks, clips).
fn open_group(markup: &mut String, element: Node, outer: bool) {
    markup.push_str("<g");
    for attribute in element.attributes() {
        if attribute.namespace().is_some() {
            continue;
        }
        let name = attribute.name();
        let positional = matches!(
            name,
            "x" | "y" | "dx" | "dy" | "rotate" | "textLength" | "lengthAdjust"
        );
        let element_only = matches!(
            name,
            "id" | "opacity" | "filter" | "mask" | "clip-path" | "transform"
        );
        if positional || (!outer && element_only) {
            continue;
        }
        let _ = write!(markup, r#" {name}="{}""#, escaped(attribute.value()));
    }
    markup.push('>');
}

fn escaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
